# annotate-manifest.ps1 - add the human observation to each captured view.
#
#   .\annotate-manifest.ps1 -ObservedFile .runtime/verify/observed.json
#
# observed.json maps an image base name to { "view_observed": "...", "note": "..." }.
# The script validates that every entry carries a per-view exe sha256 and data
# root, refuses a MIXED binary set, and refuses a captured entry without an
# observation or the hard provenance fields. It never changes an image or invents
# an observation.

[CmdletBinding()]
param(
    [string]$Manifest = '.runtime/verify/views/manifest.json',
    [Parameter(Mandatory)][string]$ObservedFile
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$manifestPath = Resolve-VerifyPath $Manifest
$observedPath = Resolve-VerifyPath $ObservedFile
if (-not (Test-Path -LiteralPath $manifestPath)) { throw "manifest not found: $manifestPath" }
if (-not (Test-Path -LiteralPath $observedPath)) { throw "observation file not found: $observedPath" }

# NOTE: do not call these $manifest / $observed: PowerShell is case-insensitive,
# so they would alias the [string] parameters $Manifest and $ObservedFile and the
# parsed document would be coerced back to a string.
$manifestDoc = ConvertFrom-Json -InputObject (Get-Content -LiteralPath $manifestPath -Raw)
$observedMap = ConvertFrom-Json -InputObject (Get-Content -LiteralPath $observedPath -Raw)
$entries = @($manifestDoc.views)
if ($entries.Count -eq 0) { throw 'manifest has no views array or it is empty' }

$updated = @()
$unobserved = @()
foreach ($entry in $entries) {
    $name = [string]$entry.name
    # Property names may contain dots (settings.general); resolve by name.
    $record = $observedMap.PSObject.Properties | Where-Object { $_.Name -eq $name } | Select-Object -First 1
    if ($null -eq $record) {
        $unobserved += $name
        $updated += $entry
        continue
    }
    $observation = [string]$record.Value.view_observed
    $note = if ($null -ne $record.Value.PSObject.Properties['note']) { [string]$record.Value.note } else { '' }
    $entry | Add-Member -NotePropertyName view_observed -NotePropertyValue $observation -Force
    # Alias named in the Lead hard-field list; identical value, never a second claim.
    $entry | Add-Member -NotePropertyName observed_view -NotePropertyValue $observation -Force
    $entry | Add-Member -NotePropertyName observation_note -NotePropertyValue $note -Force
    $entry | Add-Member -NotePropertyName observation_source -NotePropertyValue 'png inspection by verify lane' -Force
    $updated += $entry
}

$views = @($updated)
$hashes = @($views | ForEach-Object { $_.exe_sha256 } | Where-Object { $_ } | Sort-Object -Unique)
$roots = @($views | ForEach-Object { $_.data_root } | Where-Object { $_ } | Sort-Object -Unique)
$single = ($hashes.Count -eq 1)
$missing = @($views | Where-Object {
    $_.status -eq 'captured' -and (
        [string]::IsNullOrWhiteSpace([string]$_.view_observed) -or
        [string]::IsNullOrWhiteSpace([string]$_.data_root) -or
        $null -eq $_.data_root_proven -or
        [string]::IsNullOrWhiteSpace([string]$_.exe_sha256)
    )
})
$captureSet = [pscustomobject]@{
    exe_sha256       = if ($single) { $hashes[0] } else { 'MIXED' }
    single_binary    = $single
    data_roots       = $roots
    observed_views   = @($views | Where-Object { -not [string]::IsNullOrWhiteSpace([string]$_.view_observed) } | ForEach-Object { $_.name })
    unobserved_views = $unobserved
    observer         = 'verify lane, direct image inspection'
    annotated_at     = (Get-Date).ToString('o')
    evidence_notes   = 'Built desktop window only. .runtime/verify/ui/*.png are DEV-HARNESS browser captures (dev.html + mocked __TAURI__), NOT app evidence; tall-window and -min images are labelled verification-only sizes.'
}
$out = [pscustomobject]@{
    generated_at = if ($null -ne $manifestDoc.PSObject.Properties['generated_at']) { $manifestDoc.generated_at } else { (Get-Date).ToString('o') }
    capture_set  = $captureSet
    views        = $views
}
$out | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding utf8
Write-Host "[annotate] single_binary=$single views=$($views.Count) unobserved=$($unobserved.Count)"
if (-not $single) { throw "MIXED binary set: $($hashes -join ', ')" }
if ($unobserved.Count -gt 0) { throw ("no observation for: " + ($unobserved -join ', ')) }
if ($missing.Count -gt 0) {
    throw ("captured entries missing a hard provenance/observation field: " + (($missing | ForEach-Object { $_.name }) -join ', '))
}
Write-Host '[annotate] every captured entry has view_observed + data_root + data_root_proven + exe_sha256'
