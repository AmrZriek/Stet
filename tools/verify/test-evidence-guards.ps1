# Offline provenance regressions. Synthetic bytes are NOT rendered UI evidence.
[CmdletBinding()]
param()
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$scratch = Join-Path $workspace ('.runtime/verify-guard-tests/' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch -Force | Out-Null
$image = Join-Path $scratch 'synthetic-integrity-only.dat'
[IO.File]::WriteAllBytes($image, [byte[]](1, 2, 3, 4))
$entry = [ordered]@{
    name='fixture'; view='review'; view_observed='synthetic metadata only'; status='captured'
    data_root=$scratch; data_root_proven=$true; exe_sha256=('a' * 64)
    png=$image; sha256=(Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash
    bytes=4; width=1; height=1; capture_size='frozen'; frozen_size_capture=$true
}
$manifest = Join-Path $scratch 'manifest.json'
$report = Join-Path $scratch 'report.json'
$pwsh = (Get-Process -Id $PID).Path
function Audit-Check([string]$id) {
    @{capture_set=@{exe_sha256=('a' * 64);single_binary=$true;evidence_notes='verification-only synthetic metadata'};views=@($entry)} |
        ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifest -Encoding utf8
    & $pwsh -NoProfile -File (Join-Path $PSScriptRoot 'audit-evidence-set.ps1') -ViewsManifest $manifest -TrayDir (Join-Path $scratch 'no-tray') -OutFile $report | Out-Null
    # The intentionally partial set fails other checks. Inspect the named path,
    # whose positive control must pass before its adversarial cases can count.
    $result = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
    $check = @($result.checks | Where-Object id -EQ $id)
    if ($check.Count -ne 1) { throw "Missing/duplicate $id check" }
    return $check[0].status
}
if ((Audit-Check 'views.provenance') -ne 'pass') { throw 'positive provenance control failed' }
$entry.data_root_proven = $false
if ((Audit-Check 'views.provenance') -ne 'fail') { throw 'false root proof was accepted' }
$entry.data_root_proven = 'true'
if ((Audit-Check 'views.provenance') -ne 'fail') { throw 'string root proof was accepted' }
$entry.data_root_proven = $true
$entry.sha256 = ''
if ((Audit-Check 'image.fixture') -ne 'fail') { throw 'missing image hash was accepted' }
$entry.sha256 = (Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash
$entry.bytes = 0
if ((Audit-Check 'image.fixture') -ne 'fail') { throw 'missing image size was accepted' }
$outside = Join-Path $workspace '.runtime/verify/data-sibling-refused'
$refused = $false
try { & (Join-Path $PSScriptRoot 'seed-data.ps1') -Root $outside | Out-Null } catch { $refused = $true }
if (-not $refused) { throw 'seed root prefix sibling was accepted' }
Write-Host '[ok] 6 offline provenance/containment guards (no UI evidence captured)'
