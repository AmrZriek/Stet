# capture-all.ps1 - one command: the complete final evidence pass on ONE binary.
#
#   .\capture-all.ps1                       # build, seed, hook-check, all captures
#   .\capture-all.ps1 -SkipBuild            # reuse the current release binary
#   .\capture-all.ps1 -ObservedFile .runtime/verify/observed.json   # + annotate
#
# Order: build (optional) -> pin exe sha -> seed synthetic roots -> prove the
# section-15 overrides -> frozen-size views on one root each -> fresh-profile
# welcome/history -> history detail (UIA Invoke) -> labelled tall-window
# captures -> labelled minimum-size captures -> re-pin exe sha. If the binary
# changes during the run the pass fails loudly: a mixed set is never acceptable.
# Nothing is deleted; views/ is (re)written for this binary only.

[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$NoSeed,
    [switch]$NoHook,
    [string]$ObservedFile,
    [int]$TallWidth = 776,
    [int]$TallHeightWriting = 2200,
    [int]$TallHeightModels = 2600,
    [int]$TallHeightAbout = 2200,
    [int]$MinOuterWidth = 636,
    [int]$MinOuterHeight = 519,
    # Optional: probe whether WebView2 now exposes a scrollable pane; if it does,
    # capture the scrolled Settings state as extra in-window evidence.
    [switch]$SkipScrollProbe
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Assert-InteractiveDesktop
$workspace = Get-WorkspaceRoot
$exePath = Join-Path $workspace 'target/release/stet-v2-desktop.exe'
$viewsOut = Join-Path $workspace '.runtime/verify/views'
$seeded = '.runtime/verify/data/seeded'
$seededWelcome = '.runtime/verify/data/seeded-welcome'
$seededFresh = '.runtime/verify/data/seeded-welcome-fresh'

$running = @(Get-Process -Name stet-v2-desktop -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    throw "A stet-v2-desktop process is already running (pid $($running[0].Id)); refusing to capture while another instance could be the window under test."
}

# A pass must not inherit stale entries or stray images. Anything already in
# views/ is moved (never deleted) into archive/07-pre-run-<stamp>/ first.
New-Item -ItemType Directory -Force -Path (Join-Path $workspace '.runtime/verify/archive') | Out-Null
$existing = @(Get-ChildItem -LiteralPath $viewsOut -File -ErrorAction SilentlyContinue)
if ($existing.Count -gt 0) {
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $oldDir = Join-Path $workspace (".runtime/verify/archive/07-pre-run-" + $stamp)
    New-Item -ItemType Directory -Force -Path $oldDir | Out-Null
    foreach ($file in $existing) { Move-Item -LiteralPath $file.FullName -Destination $oldDir -Force }
    Write-Host ("[capture-all] archived " + $existing.Count + " stale view files -> " + $oldDir)
}

Write-Host '[capture-all] 1/8 build (or reuse)'
if (-not $SkipBuild) {
    Push-Location $workspace
    try {
        $buildOutput = & cargo build --release -p stet-v2-desktop --locked 2>&1
        $buildExit = $LASTEXITCODE
    } finally { Pop-Location }
    if ($buildExit -ne 0) {
        throw ("Release build failed (exit $buildExit); no evidence captured. Tail:" + [Environment]::NewLine + (($buildOutput | Select-Object -Last 20 | Out-String).Trim()))
    }
}
if (-not (Test-Path -LiteralPath $exePath)) { throw "missing $exePath" }
$hashBefore = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "[capture-all] binary sha256=$hashBefore"

Write-Host '[capture-all] 2/8 synthetic data roots'
if (-not $NoSeed) {
    & "$PSScriptRoot\seed-data.ps1" | Out-Null
    & "$PSScriptRoot\seed-data.ps1" -Root $seededWelcome -ShowWelcome | Out-Null
    & "$PSScriptRoot\seed-data.ps1" -Root $seededFresh -ShowWelcome -HistoryOff | Out-Null
}

Write-Host '[capture-all] 3/8 verification-override proof'
if (-not $NoHook) {
    & "$PSScriptRoot\check-hook.ps1" -SkipBuild | Out-Null
}

Write-Host '[capture-all] 4/8 frozen-size views (one data root per launch)'
& "$PSScriptRoot\capture-views.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views @(
    'review', 'history', 'settings', 'settings.general', 'settings.shortcuts',
    'settings.writing', 'settings.models', 'settings.chat', 'settings.about', 'chat', 'about'
)
& "$PSScriptRoot\capture-views.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seededWelcome -AppendManifest -Views welcome
& "$PSScriptRoot\capture-views.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seededFresh -AppendManifest -Tag fresh -Views welcome,history

Write-Host '[capture-all] 5/8 history detail (UIA Invoke interaction fallback)'
& "$PSScriptRoot\capture-detail.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -NameContains 'synthetic form' -Name history-detail

Write-Host '[capture-all] 6/8 labelled tall-window captures (verification-only)'
& "$PSScriptRoot\capture-sized.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views settings.writing -OuterWidth $TallWidth -OuterHeight $TallHeightWriting -Suffix tall
& "$PSScriptRoot\capture-sized.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views settings.models -OuterWidth $TallWidth -OuterHeight $TallHeightModels -Suffix tall
& "$PSScriptRoot\capture-sized.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views settings.about,about -OuterWidth $TallWidth -OuterHeight $TallHeightAbout -Suffix tall

Write-Host '[capture-all] 6b/8 optional scrolled-panel probe (read-only)'
$scrollNote = [ordered]@{ probed = $false; scrollable = $false; captured = $false; detail = 'probe skipped' }
if (-not $SkipScrollProbe) {
    $probeLaunch = Join-Path $viewsOut '.launch-scrollprobe.json'
    $probePid = $null
    try {
        & (Join-Path $PSScriptRoot 'launch.ps1') -DataRoot $seeded -View settings.writing -SkipBuild -OutFile $probeLaunch -RequireDataRoot | Out-Null
        $probeMeta = Get-Content -LiteralPath $probeLaunch -Raw | ConvertFrom-Json
        $probePid = [int]$probeMeta.pid
        $probeOut = & powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'uia-scrollable.ps1') -ProcessId $probePid
        $probeExit = $LASTEXITCODE
        $scrollNote.probed = $true
        if ($probeExit -eq 0 -and $probeOut) {
            $scrollNote.scrollable = $true
            $scrollNote.detail = (($probeOut | Out-String) -replace '\s+', ' ').Trim()
        } else {
            $scrollNote.detail = 'no scrollable pane exposed by this WebView2 accessibility tree'
        }
    } catch {
        $scrollNote.detail = "probe failed: $($_.Exception.Message)"
    } finally {
        if ($null -ne $probePid) {
            try { [void](Stop-AppByPid -ProcessId $probePid) } catch { Write-Warning $_.Exception.Message }
        }
    }
    if ($scrollNote.scrollable) {
        try {
            & "$PSScriptRoot\capture-scrolled.ps1" -SkipBuild -DataRoot $seeded -OutDir $viewsOut -Views settings.writing,settings.models -Scrolls 2
            $scrollNote.captured = $true
        } catch {
            $scrollNote.detail = "scrollable pane found but scrolled capture failed: $($_.Exception.Message)"
        }
    }
}
$scrollNote | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $viewsOut 'scroll-probe.json') -Encoding utf8

Write-Host '[capture-all] 7/8 labelled minimum-size captures (620x480 client)'
& "$PSScriptRoot\capture-sized.ps1" -SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views review,settings.general -OuterWidth $MinOuterWidth -OuterHeight $MinOuterHeight -Suffix min

Write-Host '[capture-all] 8/8 re-pin the binary'
$hashAfter = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($hashAfter -ne $hashBefore) {
    throw "The binary changed during the pass ($hashBefore -> $hashAfter). The set is mixed and must be recaptured."
}

if (-not [string]::IsNullOrWhiteSpace($ObservedFile)) {
    Write-Host '[capture-all] annotate with inspected observations'
    & "$PSScriptRoot\annotate-manifest.ps1" -Manifest (Join-Path $viewsOut 'manifest.json') -ObservedFile $ObservedFile
}

$manifestPath = Join-Path $viewsOut 'manifest.json'
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
# Evidence notes are part of the manifest so no reader can mistake side material
# for app evidence: the ui/ folder holds DEV-HARNESS browser captures, not this app.
$evidenceNotes = 'This set is the built desktop window only (PrintWindow of stet-v2-desktop.exe). ' +
    '.runtime/verify/ui/*.png are DEV-HARNESS captures (web/dev.html with a mocked __TAURI__), NOT app evidence and not part of this set. ' +
    'tall-window and -min images are labelled verification-only sizes, never the shipped 760x560 layout.'
$captureSet = $manifest.capture_set
$captureSet | Add-Member -NotePropertyName evidence_notes -NotePropertyValue $evidenceNotes -Force
$manifest | Add-Member -NotePropertyName capture_set -NotePropertyValue $captureSet -Force
$manifest | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding utf8
Write-Host "[capture-all] manifest: $manifestPath"
Write-Host "[capture-all] exe_sha256: $hashBefore   views: $($manifest.views.Count)"
$manifest.views | Select-Object name, status, width, height, bytes | Format-Table -AutoSize | Out-String | Write-Host
if (@($manifest.views | Where-Object { $_.exe_sha256 -ne $hashBefore }).Count -gt 0) {
    throw 'At least one view was captured from a different binary; refusing the set.'
}
