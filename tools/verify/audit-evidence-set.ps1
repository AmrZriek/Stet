# audit-evidence-set.ps1 - post-run gate for a COMPLETE evidence set; records nothing new.
#
#   pwsh -NoProfile -File tools/verify/audit-evidence-set.ps1
#   pwsh -NoProfile -File tools/verify/audit-evidence-set.ps1 -RequireTray
#
# It verifies, from the written artifacts only:
#   - the product-view manifest exists, is one binary hash, and every captured
#     entry has data_root + data_root_proven + exe_sha256 + a human observation;
#   - the PNG files still match the recorded sha256/size (evidence not silently
#     replaced), and every contracted section-15 view is present;
#   - frozen Review plus labelled tall-window and minimum-size captures exist and
#     are still labelled verification-only;
#   - the tray set in .runtime/verify/tray is captured from the same binary hash,
#     its images match, and its note exists.
# Exit 0 only when no FAIL check fired; -RequireTray turns a missing tray set into
# a failure (use it for the final handoff, not mid-change).

[CmdletBinding()]
param(
    [string]$ViewsManifest = '.runtime/verify/views/manifest.json',
    [string]$TrayDir = '.runtime/verify/tray',
    [switch]$RequireTray,
    [string]$OutFile
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$workspace = Get-WorkspaceRoot
$newline = [string][char]10
$checks = New-Object System.Collections.Generic.List[object]
function Add-Check([string]$id, [string]$status, [string]$detail) {
    $checks.Add([pscustomobject]@{ id = $id; status = $status; detail = $detail })
}
function Get-ContractViewIds {
    $path = Join-Path $workspace 'crates/stet-desktop/UI-CONTRACT.md'
    if (-not (Test-Path -LiteralPath $path)) { return @() }
    $text = Get-Content -LiteralPath $path -Raw
    $start = $text.IndexOf('## 15.')
    if ($start -lt 0) { return @() }
    $rest = $text.Substring($start)
    $next = $rest.IndexOf($newline + '## ', 3)
    $section = if ($next -gt 0) { $rest.Substring(0, $next) } else { $rest }
    $acceptedLine = @($section -split [char]10 | Where-Object { $_.Contains('accepted:') }) | Select-Object -First 1
    if (-not $acceptedLine) { return @() }
    $row = $acceptedLine.Substring($acceptedLine.IndexOf('accepted:'))
    @([regex]::Matches($row, '\x60([a-z][a-z0-9.]*)\x60') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
}
function Test-Image([string]$Path, [string]$Sha, [long]$Bytes, [string]$Label) {
    if ([string]::IsNullOrWhiteSpace($Path)) { Add-Check "image.$Label" 'fail' "$Label has no recorded path"; return }
    if ($Sha -notmatch '^[a-fA-F0-9]{64}$' -or $Bytes -le 0) { Add-Check "image.$Label" 'fail' "$Label has no valid recorded hash/size"; return }
    $full = if ([System.IO.Path]::IsPathRooted($Path)) { $Path } else { Join-Path $workspace $Path }
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { Add-Check "image.$Label" 'fail' "$Label image is missing: $full"; return }
    $actual = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Sha -and $actual -ne $Sha.ToLowerInvariant()) { Add-Check "image.$Label" 'fail' "$Label image hash differs from the manifest (evidence changed)"; return }
    $size = (Get-Item -LiteralPath $full).Length
    if ($Bytes -gt 0 -and $size -ne $Bytes) { Add-Check "image.$Label" 'fail' "$Label image size $size differs from recorded $Bytes"; return }
    if ($size -le 0) { Add-Check "image.$Label" 'fail' "$Label image is empty"; return }
    Add-Check "image.$Label" 'pass' "$Label image exists and matches its recorded hash"
}

$viewIds = @(Get-ContractViewIds)
Add-Check 'contract.view_ids' ($(if ($viewIds.Count -gt 0) { 'pass' } else { 'fail' })) $(if ($viewIds.Count -gt 0) { "section 15 accepts $($viewIds.Count) views" } else { 'could not parse UI-CONTRACT.md section 15' })

# --- product-view set -------------------------------------------------------
$manifestPath = Resolve-VerifyPath $ViewsManifest
$doc = $null
if (Test-Path -LiteralPath $manifestPath) {
    try { $doc = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json; Add-Check 'views.manifest' 'pass' "manifest: $manifestPath" }
    catch { Add-Check 'views.manifest' 'fail' "manifest is unreadable: $($_.Exception.Message)" }
} else { Add-Check 'views.manifest' 'fail' "manifest not found: $manifestPath" }

$setHash = $null
$entries = @()
if ($null -ne $doc) {
    $entries = @($doc.views)
    if ($entries.Count -eq 0) { Add-Check 'views.entries' 'fail' 'manifest has no views array or it is empty' }
    else { Add-Check 'views.entries' 'pass' "$($entries.Count) manifest entries" }
    $setHash = [string]$doc.capture_set.exe_sha256
    if ([string]::IsNullOrWhiteSpace($setHash) -or $setHash -eq 'MIXED') { Add-Check 'views.single_binary' 'fail' 'capture_set.exe_sha256 is missing or MIXED' }
    else { Add-Check 'views.single_binary' 'pass' "one binary hash: $setHash" }
    $single = $doc.capture_set.single_binary
    if ($null -ne $single -and -not [bool]$single) { Add-Check 'views.single_binary_flag' 'fail' 'capture_set.single_binary is false' }
    $notes = [string]$doc.capture_set.evidence_notes
    if ($notes -match 'verification-only') { Add-Check 'views.evidence_notes' 'pass' 'capture_set.evidence_notes carry the tall/min verification-only disclaimer' }
    else { Add-Check 'views.evidence_notes' 'warn' 'capture_set.evidence_notes do not mention the verification-only sizes' }
}

$captured = @()
$missingFields = New-Object System.Collections.Generic.List[string]
if ($entries.Count -gt 0) {
    foreach ($entry in $entries) {
        if ($entry.status -ne 'captured') {
            Add-Check 'views.capture_status' 'fail' "entry '$($entry.name)' status=$($entry.status) error=$($entry.error)"
            continue
        }
        $captured += $entry
        $problems = @()
        if ([string]::IsNullOrWhiteSpace([string]$entry.view_observed)) { $problems += 'view_observed' }
        if ([string]::IsNullOrWhiteSpace([string]$entry.data_root)) { $problems += 'data_root' }
        if ($entry.data_root_proven -isnot [bool] -or $entry.data_root_proven -ne $true) { $problems += 'data_root_proven must be true' }
        if ([string]::IsNullOrWhiteSpace([string]$entry.exe_sha256)) { $problems += 'exe_sha256' }
        if ($setHash -and $entry.exe_sha256 -ne $setHash) { $problems += 'exe_sha256!=set' }
        if ($problems.Count -gt 0) { $missingFields.Add("$($entry.name): $($problems -join ',')") }
        Test-Image ([string]$entry.png) ([string]$entry.sha256) ([long]$entry.bytes) ([string]$entry.name)
        if ([int]$entry.width -le 0 -or [int]$entry.height -le 0) { Add-Check "view.$($entry.name).size" 'fail' "entry '$($entry.name)' has no pixel size" }
    }
    if ($missingFields.Count -eq 0) { Add-Check 'views.provenance' 'pass' 'every captured entry has view_observed + data_root + data_root_proven + exe_sha256 (equal to the set hash)' }
    else { Add-Check 'views.provenance' 'fail' ('entries missing hard provenance/observation fields: ' + ($missingFields -join '; ')) }
}

if ($viewIds.Count -gt 0 -and $captured.Count -gt 0) {
    $missingViews = @($viewIds | Where-Object { $id = $_; -not (@($captured | Where-Object { $_.view -eq $id }).Count -gt 0) })
    if ($missingViews.Count -eq 0) { Add-Check 'views.contract_coverage' 'pass' "every contracted view has a captured entry ($($viewIds.Count))" }
    else { Add-Check 'views.contract_coverage' 'fail' ('no captured entry for: ' + ($missingViews -join ', ')) }
}

$frozenReview = @($captured | Where-Object { $_.view -eq 'review' -and $_.capture_size -eq 'frozen' -and $_.frozen_size_capture -eq $true })
if ($frozenReview.Count -ge 1) { Add-Check 'views.frozen_review' 'pass' 'frozen-size Review capture present (760x560 client)' }
else { Add-Check 'views.frozen_review' 'fail' 'no frozen-size Review capture found' }

$minEntries = @($captured | Where-Object { ([string]$_.capture_size) -match 'minimum-size' })
$minReview = @($minEntries | Where-Object { $_.view -eq 'review' })
if ($minReview.Count -ge 1) { Add-Check 'views.min_review' 'pass' 'minimum-size (620x480 client) Review capture present and labelled verification-only' }
else { Add-Check 'views.min_review' 'fail' 'no minimum-size Review capture found' }
foreach ($entry in $minEntries) {
    if ($entry.frozen_size_capture -ne $false -or [string]::IsNullOrWhiteSpace([string]$entry.verification_outer_size)) {
        Add-Check 'views.min_labelled' 'fail' "minimum-size entry '$($entry.name)' is not labelled as a verification-only size"
    }
}
if ($minEntries.Count -gt 0 -and @($minEntries | Where-Object { $_.frozen_size_capture -ne $false }).Count -eq 0) {
    Add-Check 'views.min_labelled' 'pass' "all $($minEntries.Count) minimum-size entries are labelled verification-only"
}

$tallEntries = @($captured | Where-Object { ([string]$_.capture_size) -match 'tall-window' })
if ($tallEntries.Count -ge 3) { Add-Check 'views.tall' 'pass' "$($tallEntries.Count) labelled tall-window captures present" }
else { Add-Check 'views.tall' 'fail' "expected at least 3 tall-window captures, found $($tallEntries.Count)" }
foreach ($entry in $tallEntries) {
    if ($entry.frozen_size_capture -ne $false -or [string]::IsNullOrWhiteSpace([string]$entry.verification_outer_size)) {
        Add-Check 'views.tall_labelled' 'fail' "tall entry '$($entry.name)' is not labelled as a verification-only size"
    }
}
if ($tallEntries.Count -gt 0 -and @($tallEntries | Where-Object { $_.frozen_size_capture -ne $false }).Count -eq 0) {
    Add-Check 'views.tall_labelled' 'pass' "all $($tallEntries.Count) tall-window entries are labelled verification-only"
}

# --- tray set ---------------------------------------------------------------
$trayJson = Join-Path (Resolve-VerifyPath $TrayDir) 'tray-menu.json'
$trayNote = Join-Path (Resolve-VerifyPath $TrayDir) 'tray-menu.md'
if (-not (Test-Path -LiteralPath $trayJson)) {
    $status = if ($RequireTray) { 'fail' } else { 'warn' }
    Add-Check 'tray.set' $status "no tray set at $trayJson; run tools/verify/tray-capture.ps1 after the final build"
} else {
    try {
        $tray = Get-Content -LiteralPath $trayJson -Raw | ConvertFrom-Json
        $trayHash = [string]$tray.capture_set.exe_sha256
        if ($tray.status -eq 'captured') {
            Add-Check 'tray.captured' 'pass' 'tray set reports status=captured'
        } else {
            $status = if ($RequireTray) { 'fail' } else { 'warn' }
            Add-Check 'tray.captured' $status "tray set is not captured: $($tray.reason)"
        }
        if ($setHash -and $trayHash -eq $setHash) { Add-Check 'tray.same_binary' 'pass' 'tray set and product-view set share one binary hash' }
        else { Add-Check 'tray.same_binary' 'fail' "tray binary ($trayHash) differs from the product-view set ($setHash); the set is mixed" }
        if (Test-Path -LiteralPath $trayNote) { Add-Check 'tray.note' 'pass' "tray note exists: $trayNote" }
        else { Add-Check 'tray.note' 'fail' "tray note missing: $trayNote" }
        if ([string]::IsNullOrWhiteSpace([string]$tray.menu.opened_by)) { Add-Check 'tray.method' 'fail' 'tray JSON does not record how the menu was opened' }
        else { Add-Check 'tray.method' 'pass' "menu opened by: $($tray.menu.opened_by)" }
        $menuItems = @($tray.menu_items)
        if ($menuItems.Count -gt 0) { Add-Check 'tray.structure' 'pass' "$($menuItems.Count) top-level menu items recorded from the live native menu" }
        elseif ($tray.inventory_error) { Add-Check 'tray.structure' 'warn' "menu structure unavailable: $($tray.inventory_error)" }
        else { Add-Check 'tray.structure' 'fail' 'tray JSON has no menu_items' }
        $images = @($tray.images)
        if ($images.Count -ge 1) { Add-Check 'tray.images' 'pass' "$($images.Count) tray images recorded" }
        else { Add-Check 'tray.images' 'fail' 'tray JSON records no images' }
        foreach ($img in $images) {
            Test-Image ([string]$img.data.path) ([string]$img.data.sha256) ([long]$img.data.bytes) ([string]$img.kind)
        }
        $topLevel = @($images | Where-Object { $_.kind -eq 'tray-menu' })
        if ($topLevel.Count -ge 1) { Add-Check 'tray.top_level' 'pass' 'top-level tray-menu image present' }
        else { Add-Check 'tray.top_level' 'fail' 'no top-level tray-menu image recorded' }
        if (-not $tray.capture_set.single_binary) { Add-Check 'tray.single_binary' 'fail' 'tray capture_set.single_binary is false' }
    } catch { Add-Check 'tray.set' 'fail' "tray JSON is unreadable: $($_.Exception.Message)" }
}

# --- current binary vs set (informational) ----------------------------------
$exePath = Join-Path $workspace 'target/release/stet-v2-desktop.exe'
if ((Test-Path -LiteralPath $exePath) -and $setHash) {
    $current = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($current -eq $setHash) { Add-Check 'binary.matches_set' 'pass' 'the release binary on disk is the one the set was captured from' }
    else { Add-Check 'binary.matches_set' 'warn' "the release binary on disk ($current) is not the set binary ($setHash); this is fine for a kept pre-final set but the final handoff must match" }
}

$failCount = @($checks | Where-Object { $_.status -eq 'fail' }).Count
$warnCount = @($checks | Where-Object { $_.status -eq 'warn' }).Count
$verdict = if ($failCount -gt 0) { 'fail' } elseif ($warnCount -gt 0) { 'pass_with_warnings' } else { 'pass' }

$report = [ordered]@{
    tool = 'tools/verify/audit-evidence-set.ps1'
    generated_at = (Get-Date).ToString('o')
    verdict = $verdict
    failures = $failCount
    warnings = $warnCount
    require_tray = [bool]$RequireTray
    views_manifest = $manifestPath
    capture_set_sha256 = $setHash
    captures = $captured.Count
    checks = $checks.ToArray()
}
if ([string]::IsNullOrWhiteSpace($OutFile)) {
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $OutFile = ".runtime/verify/audit-$stamp.json"
}
$outPath = Resolve-VerifyPath $OutFile
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outPath) | Out-Null
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $outPath -Encoding utf8

Write-Host "[audit] verdict=$verdict failures=$failCount warnings=$warnCount"
$checks | ForEach-Object { Write-Host ("  [{0,-4}] {1}: {2}" -f $_.status.ToUpperInvariant(), $_.id, $_.detail) }
Write-Host "[audit] report -> $outPath"
if ($failCount -gt 0) { exit 1 }
exit 0
