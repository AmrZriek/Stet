# tray-inventory.ps1 - structural tray evidence from the binary + source, with NO UI injection.
#
#   pwsh -NoProfile -File tools/verify/tray-inventory.ps1
#   pwsh -NoProfile -File tools/verify/tray-inventory.ps1 -OutFile .runtime/verify/tray/binary-inventory.json
#   pwsh -NoProfile -File tools/verify/tray-inventory.ps1 -RequireAll   # exit 1 if a source label is missing
#
# What it proves: which tray menu label/id string LITERALS the current release
# binary contains (UTF-8 byte scan), compared with the labels and id constants
# the current crates/stet-desktop/src/tray.rs declares. A label the source
# declares but the binary lacks means the binary predates the source or the label
# is assembled differently at runtime - exactly the check needed while the tray
# menu is being rebuilt.
#
# What it does NOT prove: the constructed native menu (submenu nesting, enabled
# states, order) and the id -> action mapping. Those are unit-tested in
# crates/stet-desktop/src/tray.rs; this script records the current test names and
# the command, but does not run cargo (no build and no UI interaction here).
#
# Reference: docs/OWNER-VERIFICATION.md section 14, crates/stet-desktop/UI-CONTRACT.md section 7.

[CmdletBinding()]
param(
    [string]$Exe = 'target/release/stet-v2-desktop.exe',
    [string]$Source = 'crates/stet-desktop/src/tray.rs',
    [string]$OutFile = '.runtime/verify/tray/binary-inventory.json',
    [switch]$RequireAll
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$workspace = Get-WorkspaceRoot
$exePath = Resolve-VerifyPath $Exe
$sourcePath = Resolve-VerifyPath $Source
$outPath = Resolve-VerifyPath $OutFile
$verifyBase = [System.IO.Path]::GetFullPath((Join-Path $workspace '.runtime/verify')).TrimEnd('\')
$outFull = [System.IO.Path]::GetFullPath($outPath)
if (-not $outFull.StartsWith($verifyBase, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to write outside .runtime/verify: $outFull"
}
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) { throw "Desktop executable not found: $exePath" }

function ConvertFrom-RustLiteral {
    param([Parameter(Mandatory)][string]$Literal)
    $sb = New-Object System.Text.StringBuilder
    $i = 0
    while ($i -lt $Literal.Length) {
        $ch = $Literal[$i]
        if ($ch -eq [char]92 -and ($i + 1) -lt $Literal.Length) {
            $n = $Literal[$i + 1]
            switch ($n) {
                ([char]92) { [void]$sb.Append([char]92); $i += 2 }
                ([char]34) { [void]$sb.Append([char]34); $i += 2 }
                'n' { [void]$sb.Append([char]10); $i += 2 }
                'r' { [void]$sb.Append([char]13); $i += 2 }
                't' { [void]$sb.Append([char]9); $i += 2 }
                '0' { [void]$sb.Append([char]0); $i += 2 }
                'u' {
                    if (($i + 2) -lt $Literal.Length -and $Literal[$i + 2] -eq [char]123) {
                        $close = $Literal.IndexOf([char]125, $i + 3)
                        if ($close -gt 0) {
                            $hex = $Literal.Substring($i + 3, $close - ($i + 3))
                            try { [void]$sb.Append([char][Convert]::ToInt32($hex, 16)) } catch { [void]$sb.Append('?') }
                            $i = $close + 1
                        } else { [void]$sb.Append($n); $i += 2 }
                    } else { [void]$sb.Append($n); $i += 2 }
                }
                default { [void]$sb.Append($n); $i += 2 }
            }
        } else {
            [void]$sb.Append($ch)
            $i++
        }
    }
    $sb.ToString()
}

$report = [ordered]@{
    tool = 'tools/verify/tray-inventory.ps1'
    generated_at = (Get-Date).ToString('o')
    method = 'UTF-8 literal scan of the release exe compared with the label/id literals declared in the current tray source; no launch, no UI Automation, no input'
    reference = 'docs/OWNER-VERIFICATION.md section 14; crates/stet-desktop/UI-CONTRACT.md section 7'
    exe = $exePath
    exe_sha256 = $null
    exe_bytes = $null
    exe_last_write = $null
    source = $sourcePath
    source_sha256 = $null
    source_error = $null
    id_constants = @()
    header_labels = @()
    menu_labels = @()
    prefix_constants = @()
    test_names = @()
    labels_checked = @()
    labels_found = @()
    labels_missing = @()
    ids_checked = @()
    ids_found = @()
    ids_missing = @()
    summary = $null
}
$report.exe_sha256 = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
$exeItem = Get-Item -LiteralPath $exePath
$report.exe_bytes = $exeItem.Length
$report.exe_last_write = $exeItem.LastWriteTime.ToString('o')

# --- source inventory -------------------------------------------------------
$idValues = @()
$headerValues = @()
$labels = @()
$prefixes = @()
$tests = @()
if (-not (Test-Path -LiteralPath $sourcePath)) {
    $report.source_error = "source not found: $sourcePath"
} else {
    try {
        $report.source_sha256 = (Get-FileHash -LiteralPath $sourcePath -Algorithm SHA256).Hash.ToLowerInvariant()
        $text = Get-Content -LiteralPath $sourcePath -Raw
        # id module constants: pub const NAME: &str = "value";
        foreach ($m in [regex]::Matches($text, 'pub const ([A-Z_0-9]+): &str = "((?:[^"\\]|\\.)*)";')) {
            $idValues += [pscustomobject]@{ name = $m.Groups[1].Value; value = ConvertFrom-RustLiteral $m.Groups[2].Value }
        }
        # header / standalone labels: const NAME: &str = "value";
        foreach ($m in [regex]::Matches($text, '(?<!pub )const ([A-Z_0-9]+): &str = "((?:[^"\\]|\\.)*)";')) {
            $value = ConvertFrom-RustLiteral $m.Groups[2].Value
            if ($m.Groups[1].Value -like 'HEADER_*' -or $m.Groups[1].Value -eq 'NO_RECENTS_LABEL') {
                $headerValues += [pscustomobject]@{ name = $m.Groups[1].Value; value = $value }
            }
        }
        # literal labels in real menu construction only: MenuItem/CheckMenuItem/Submenu::with_id(...)
        # (never assert_eq! strings from the test module, which would fake expectations)
        foreach ($m in [regex]::Matches($text, '(?s)(?:MenuItem|CheckMenuItem|Submenu)::with_id\((?:[^)]*?)id::([A-Z_0-9]+)(?:[^)]*?)"((?:[^"\\]|\\.)*)"')) {
            $value = ConvertFrom-RustLiteral $m.Groups[2].Value
            if (-not [string]::IsNullOrWhiteSpace($value)) {
                $labels += [pscustomobject]@{ id = $m.Groups[1].Value; value = $value }
            }
        }
        # prefix constants used to build dynamic item ids
        foreach ($m in [regex]::Matches($text, 'const ([A-Z_0-9]+_PREFIX): &str = "((?:[^"\\]|\\.)*)";')) {
            $prefixes += [pscustomobject]@{ name = $m.Groups[1].Value; value = ConvertFrom-RustLiteral $m.Groups[2].Value }
        }
        $tests = @([regex]::Matches($text, '#\[test\]\s*(?:\r?\n)\s*fn\s+([a-z0-9_]+)\s*\(') | ForEach-Object { $_.Groups[1].Value })
    } catch {
        $report.source_error = $_.Exception.Message
    }
}
$report.id_constants = @($idValues | ForEach-Object { [ordered]@{ name = $_.name; value = $_.value } })
$report.header_labels = @($headerValues | ForEach-Object { [ordered]@{ name = $_.name; value = $_.value } })
$report.menu_labels = @($labels | ForEach-Object { [ordered]@{ id = $_.id; label = $_.value } })
$report.prefix_constants = @($prefixes | ForEach-Object { [ordered]@{ name = $_.name; value = $_.value } })
$report.test_names = @($tests)

# --- binary scan ------------------------------------------------------------
$bytes = [System.IO.File]::ReadAllBytes($exePath)
$haystack = [System.Text.Encoding]::Latin1.GetString($bytes)
function Test-Literal([string]$Literal) {
    if ([string]::IsNullOrEmpty($Literal)) { return $false }
    $needle = [System.Text.Encoding]::Latin1.GetString([System.Text.Encoding]::UTF8.GetBytes($Literal))
    return $haystack.Contains($needle)
}
$checkedLabels = @()
foreach ($entry in @($headerValues)) {
    if ($entry.value -match '^Stet') { $checkedLabels += [pscustomobject]@{ kind = 'header'; label = $entry.value } }
}
foreach ($entry in @($labels)) { $checkedLabels += [pscustomobject]@{ kind = 'menu_label'; label = $entry.value } }
$checkedIds = @()
foreach ($entry in @($idValues)) {
    if ($entry.value -match '^[a-z0-9]+(\.[a-z0-9]+)+$') { $checkedIds += [pscustomobject]@{ kind = 'item_id'; value = $entry.value } }
}
foreach ($entry in @($prefixes)) { $checkedIds += [pscustomobject]@{ kind = 'id_prefix'; value = $entry.value } }
foreach ($entry in $checkedLabels) {
    $report.labels_checked += $entry.label
    if (Test-Literal $entry.label) { $report.labels_found += $entry.label } else { $report.labels_missing += $entry.label }
}
foreach ($entry in $checkedIds) {
    $report.ids_checked += $entry.value
    if (Test-Literal $entry.value) { $report.ids_found += $entry.value } else { $report.ids_missing += $entry.value }
}
$report.summary = [ordered]@{
    source_labels = $report.labels_checked.Count
    labels_found = $report.labels_found.Count
    labels_missing = $report.labels_missing.Count
    ids_checked = $report.ids_checked.Count
    ids_found = $report.ids_found.Count
    ids_missing = $report.ids_missing.Count
    tests_found = $report.test_names.Count
}

New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outFull) | Out-Null
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $outFull -Encoding utf8
Write-Host "[tray-inventory] exe=$($report.exe_sha256.Substring(0,12)) source_labels=$($report.summary.source_labels) found=$($report.summary.labels_found) missing=$($report.summary.labels_missing) ids=$($report.summary.ids_checked)/$($report.summary.ids_found)"
if ($report.labels_missing.Count -gt 0) { Write-Host ("[tray-inventory] missing labels: " + (($report.labels_missing) -join ', ')) }
if ($report.ids_missing.Count -gt 0) { Write-Host ("[tray-inventory] missing ids: " + (($report.ids_missing) -join ', ')) }
Write-Host "[tray-inventory] report -> $outFull"
if ($report.source_error) { Write-Warning "[tray-inventory] source inventory incomplete: $($report.source_error)" }
if ($RequireAll -and ($report.labels_missing.Count -gt 0 -or $report.ids_missing.Count -gt 0)) { exit 1 }
exit 0
