# check-capture-readiness.ps1 - preflight for the final evidence pass; captures nothing.
#
#   pwsh -NoProfile -File tools/verify/check-capture-readiness.ps1
#
# It answers: can the final capture set be produced right now, by which exact
# commands, and does the capture driver still cover every contracted view? It
# never launches the app, never builds, never captures and never writes outside
# .runtime/verify. Blockers exit 1; warnings exit 0.
#
# Coverage is read from the contract itself: the accepted STET_VERIFY_VIEW ids
# are parsed from crates/stet-desktop/UI-CONTRACT.md section 15, and the views
# the driver requests are parsed from tools/verify/capture-all.ps1. A view the
# contract accepts but the driver never requests is a blocker.

[CmdletBinding()]
param(
    [string]$OutFile
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$workspace = Get-WorkspaceRoot
$verifyDir = Join-Path $workspace 'tools/verify'
$exePath = Join-Path $workspace 'target/release/stet-v2-desktop.exe'
$contractPath = Join-Path $workspace 'crates/stet-desktop/UI-CONTRACT.md'
$captureAll = Join-Path $verifyDir 'capture-all.ps1'
$newline = [string][char]10
$checks = New-Object System.Collections.Generic.List[object]
function Add-Check([string]$id, [string]$status, [string]$detail) {
    $checks.Add([pscustomobject]@{ id = $id; status = $status; detail = $detail })
}
function Get-Text([string]$path) { if (Test-Path -LiteralPath $path) { Get-Content -LiteralPath $path -Raw } else { $null } }

# 1. Interactive desktop (the app needs the signed-in session).
try { Assert-InteractiveDesktop; Add-Check 'desktop.interactive' 'pass' 'an interactive desktop session is available' }
catch { Add-Check 'desktop.interactive' 'fail' $_.Exception.Message }

# 2. Release binary.
if (Test-Path -LiteralPath $exePath -PathType Leaf) {
    $exeItem = Get-Item -LiteralPath $exePath
    $hash = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
    Add-Check 'binary.present' 'pass' "target/release/stet-v2-desktop.exe sha256=$hash bytes=$($exeItem.Length) last_write=$($exeItem.LastWriteTime.ToString('o'))"
} else {
    Add-Check 'binary.present' 'fail' 'target/release/stet-v2-desktop.exe does not exist'
    $hash = $null
}

# 2b. The binary must not predate the last desktop-crate source edit: a stale
# binary would produce a set that cannot be the final evidence.
$crateDir = Join-Path $workspace 'crates/stet-desktop'
if ((Test-Path -LiteralPath $exePath) -and (Test-Path -LiteralPath $crateDir)) {
    $latestSource = @(Get-ChildItem -LiteralPath $crateDir -Recurse -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1)
    if ($latestSource.Count -gt 0) {
        $exeTime = (Get-Item -LiteralPath $exePath).LastWriteTime
        if ($exeTime -lt $latestSource[0].LastWriteTime) {
            Add-Check 'binary.fresh' 'warn' "the release binary (last write $($exeTime.ToString('o'))) predates the newest stet-desktop source file ($($latestSource[0].FullName), $($latestSource[0].LastWriteTime.ToString('o'))); the final build must come after the last source edit"
        } else {
            Add-Check 'binary.fresh' 'pass' 'the release binary is newer than every stet-desktop source file'
        }
    }
}

# 3. No app already running / no build in progress.
$app = @(Get-Process -Name stet-v2-desktop -ErrorAction SilentlyContinue)
if ($app.Count -eq 0) { Add-Check 'process.no_app' 'pass' 'no stet-v2-desktop process is running' }
else { Add-Check 'process.no_app' 'fail' "stet-v2-desktop is already running (pid $($app[0].Id)); capture-all refuses to run in that state" }
$build = @(Get-Process cargo, rustc -ErrorAction SilentlyContinue)
if ($build.Count -eq 0) { Add-Check 'build.idle' 'pass' 'no cargo/rustc process is running (the binary cannot be rebuilt under the app)' }
else { Add-Check 'build.idle' 'fail' "cargo/rustc is running ($(($build | ForEach-Object { $_.ProcessName }) -join ', ')); wait for the build to finish" }

# 4. Every harness script exists and parses.
$requiredScripts = @(
    'window.ps1', 'launch.ps1', 'screenshot.ps1', 'capture-views.ps1', 'capture-sized.ps1',
    'capture-detail.ps1', 'uia-invoke.ps1', 'uia-scrollable.ps1', 'seed-data.ps1', 'check-hook.ps1',
    'annotate-manifest.ps1', 'capture-all.ps1',
    'tray-capture.ps1', 'tray-menu-capture.ps1', 'tray-inventory.ps1',
    'check-capture-readiness.ps1', 'audit-evidence-set.ps1'
)
$missingScripts = @($requiredScripts | Where-Object { -not (Test-Path -LiteralPath (Join-Path $verifyDir $_)) })
if ($missingScripts.Count -eq 0) { Add-Check 'scripts.present' 'pass' "all $($requiredScripts.Count) harness scripts exist" }
else { Add-Check 'scripts.present' 'fail' ('missing scripts: ' + ($missingScripts -join ', ')) }
$parseErrors = @()
foreach ($script in @(Get-ChildItem -LiteralPath $verifyDir -Filter '*.ps1' -File)) {
    $tokens = $null; $errors = $null
    [void][System.Management.Automation.Language.Parser]::ParseFile($script.FullName, [ref]$tokens, [ref]$errors)
    foreach ($e in @($errors)) { $parseErrors += "$($script.Name): $($e.Message)" }
}
if ($parseErrors.Count -eq 0) { Add-Check 'scripts.parse' 'pass' 'every tools/verify/*.ps1 parses cleanly' }
else { Add-Check 'scripts.parse' 'fail' ($parseErrors -join '; ') }

# 5. Contracted view ids (UI-CONTRACT section 15) vs views the driver requests.
$contractIds = @()
$contractText = Get-Text $contractPath
if ($contractText) {
    $start = $contractText.IndexOf('## 15.')
    if ($start -ge 0) {
        $rest = $contractText.Substring($start)
        $next = $rest.IndexOf($newline + '## ', 3)
        $section = if ($next -gt 0) { $rest.Substring(0, $next) } else { $rest }
        $acceptedLine = @($section -split [char]10 | Where-Object { $_.Contains('accepted:') }) | Select-Object -First 1
        if ($acceptedLine) {
            # Only the accepted: table row; later prose in section 15 also backticks
            # inspect.view, which is not a settable view id.
            $row = $acceptedLine.Substring($acceptedLine.IndexOf('accepted:'))
            $contractIds = @([regex]::Matches($row, '\x60([a-z][a-z0-9.]*)\x60') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
        }
    }
}
if ($contractIds.Count -gt 0) { Add-Check 'contract.view_ids' 'pass' ("section 15 accepts " + $contractIds.Count + ' views: ' + ($contractIds -join ', ')) }
else { Add-Check 'contract.view_ids' 'fail' 'could not parse the accepted STET_VERIFY_VIEW ids from UI-CONTRACT.md section 15' }

$driverIds = @()
$captureAllText = Get-Text $captureAll
if ($captureAllText) {
    foreach ($m in [regex]::Matches($captureAllText, "-Views\s+([A-Za-z0-9._,]+)")) {
        foreach ($token in ($m.Groups[1].Value -split ',')) {
            $t = $token.Trim()
            if ($contractIds -contains $t) { $driverIds += $t }
        }
    }
    foreach ($m in [regex]::Matches($captureAllText, "'([A-Za-z0-9._,]+)'")) {
        foreach ($token in ($m.Groups[1].Value -split ',')) {
            $t = $token.Trim()
            if ($contractIds -contains $t) { $driverIds += $t }
        }
    }
    $driverIds = @($driverIds | Select-Object -Unique)
}
if ($driverIds.Count -eq 0) { Add-Check 'driver.coverage' 'fail' 'could not parse any contracted view from capture-all.ps1' }
else {
    $uncovered = @($contractIds | Where-Object { $driverIds -notcontains $_ })
    if ($uncovered.Count -eq 0) { Add-Check 'driver.coverage' 'pass' "capture-all.ps1 requests every contracted view ($($driverIds.Count))" }
    else { Add-Check 'driver.coverage' 'fail' ('capture-all.ps1 never requests: ' + ($uncovered -join ', ')) }
}

# 6. Capture families the final set must contain (static check of the driver text).
function Add-Presence([string]$id, [string]$needle, [string]$what) {
    if (-not $captureAllText) { Add-Check $id 'fail' 'capture-all.ps1 is missing'; return }
    if ($captureAllText.Contains($needle)) { Add-Check $id 'pass' $what }
    else { Add-Check $id 'fail' "capture-all.ps1 does not contain '$needle' ($what)" }
}
Add-Presence 'family.frozen' '-SkipBuild -OutDir $viewsOut -DataRoot $seeded -Views' 'frozen-size product views on the seeded root'
Add-Presence 'family.welcome' 'seeded-welcome' 'Welcome capture from the show_welcome root'
Add-Presence 'family.fresh' 'seeded-welcome-fresh' 'fresh-profile Welcome/History capture (consent off)'
Add-Presence 'family.history_detail' 'capture-detail.ps1' 'history detail via UIA Invoke (labelled automation)'
Add-Presence 'family.tall' '-Suffix tall' 'labelled tall-window verification-only captures'
Add-Presence 'family.min' '-Suffix min' 'labelled minimum-size (620x480 client) captures'
Add-Presence 'family.min_review' '-Views review,settings.general' 'minimum-size capture includes Review'
Add-Presence 'family.chat' 'settings.chat' 'Settings-Chat view is requested'
Add-Presence 'family.about_tall' 'settings.about,about' 'Settings-About and About tall captures'

# 7. Verification data roots and hook proof.
$dataBase = Join-Path $workspace '.runtime/verify/data'
$seeded = Join-Path $dataBase 'seeded'
if (Test-Path -LiteralPath $seeded) { Add-Check 'data.seeded' 'warn' 'seeded root exists; capture-all re-seeds it (synthetic only)' }
else { Add-Check 'data.seeded' 'pass' 'seeded roots are created by capture-all/seed-data.ps1 (synthetic only, inside .runtime/verify/data)' }
Add-Presence 'hook.proof' 'check-hook.ps1' 'the STET_VERIFY/STET_DATA_ROOT override proof runs in the pass'

# 8. Tray tooling readiness.
foreach ($tool in @('tray-capture.ps1', 'tray-menu-capture.ps1', 'tray-inventory.ps1')) {
    $path = Join-Path $verifyDir $tool
    if (Test-Path -LiteralPath $path) { Add-Check "tray.tool.$tool" 'pass' "$tool is present" }
    else { Add-Check "tray.tool.$tool" 'fail' "$tool is missing" }
}
$trayNote = Join-Path $workspace '.runtime/verify/tray/tray-menu.json'
if (Test-Path -LiteralPath $trayNote) {
    try {
        $trayDoc = Get-Content -LiteralPath $trayNote -Raw | ConvertFrom-Json
        $trayHash = [string]$trayDoc.capture_set.exe_sha256
        if ($trayDoc.status -eq 'captured' -and $hash -and $trayHash -eq $hash) { Add-Check 'tray.set_current' 'pass' 'an existing tray set was captured from this exact binary hash' }
        else { Add-Check 'tray.set_current' 'warn' "an existing tray set is not from the current binary (set=$trayHash, binary=$hash); rerun tray-capture.ps1 after the final build" }
    } catch { Add-Check 'tray.set_current' 'warn' "existing tray note is unreadable: $($_.Exception.Message)" }
} else { Add-Check 'tray.set_current' 'warn' 'no tray set exists yet; run tray-capture.ps1 after the final build' }

# 9. Output location and archive.
$archive = Join-Path $workspace '.runtime/verify/archive'
if (Test-Path -LiteralPath $archive) { Add-Check 'output.archive' 'pass' 'archive directory exists (stale sets are moved there, never deleted)' }
else { Add-Check 'output.archive' 'warn' 'archive directory does not exist yet; capture-all creates it on first run' }

$failCount = @($checks | Where-Object { $_.status -eq 'fail' }).Count
$warnCount = @($checks | Where-Object { $_.status -eq 'warn' }).Count
$verdict = if ($failCount -gt 0) { 'blocked' } elseif ($warnCount -gt 0) { 'ready_with_warnings' } else { 'ready' }

$commands = [ordered]@{
    lead_build   = 'cargo build --release -p stet-v2-desktop --locked   (the Lead owns the final build; the harness never rebuilds it)'
    readiness    = 'pwsh -NoProfile -File tools/verify/check-capture-readiness.ps1'
    final_pass   = 'pwsh -NoProfile -File tools/verify/capture-all.ps1 -SkipBuild'
    tray_pass    = 'pwsh -NoProfile -File tools/verify/tray-capture.ps1'
    annotate     = 'pwsh -NoProfile -File tools/verify/annotate-manifest.ps1 -ObservedFile .runtime/verify/observed.json'
    audit        = 'pwsh -NoProfile -File tools/verify/audit-evidence-set.ps1 -RequireTray'
    inventory    = 'pwsh -NoProfile -File tools/verify/tray-inventory.ps1'
    build_variant = 'pwsh -NoProfile -File tools/verify/capture-all.ps1   (builds first; only if this lane owns the build)'
    order        = 'Lead builds once -> readiness -> capture-all.ps1 -SkipBuild -> tray-capture.ps1 (same binary) -> annotate-manifest.ps1 -> audit-evidence-set.ps1 -RequireTray. Any rebuild invalidates the whole set; rerun all of it.'
    note         = 'capture-all.ps1 -SkipBuild and tray-capture.ps1 never rebuild: they capture the release binary the Lead produced. tray-capture.ps1 uses desktop input (one physical right-click on the notification icon, and the taskbar overflow chevron when the icon is hidden there); see tools/verify/README.md.'
}

$report = [ordered]@{
    tool = 'tools/verify/check-capture-readiness.ps1'
    generated_at = (Get-Date).ToString('o')
    verdict = $verdict
    failures = $failCount
    warnings = $warnCount
    binary_sha256 = $hash
    contract_view_ids = $contractIds
    driver_view_ids = $driverIds
    checks = $checks.ToArray()
    commands = $commands
}
if ([string]::IsNullOrWhiteSpace($OutFile)) {
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $OutFile = ".runtime/verify/readiness-$stamp.json"
}
$outPath = Resolve-VerifyPath $OutFile
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outPath) | Out-Null
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $outPath -Encoding utf8

Write-Host "[readiness] verdict=$verdict failures=$failCount warnings=$warnCount"
$checks | ForEach-Object { Write-Host ("  [{0,-4}] {1}: {2}" -f $_.status.ToUpperInvariant(), $_.id, $_.detail) }
Write-Host ''
Write-Host '[readiness] final-pass commands (run from the workspace root):'
Write-Host "  1. $($commands.final_pass)"
Write-Host "  2. $($commands.tray_pass)"
Write-Host "  3. $($commands.annotate)"
Write-Host "  4. $($commands.audit)"
Write-Host "  order: $($commands.order)"
Write-Host "[readiness] report -> $outPath"
if ($failCount -gt 0) { exit 1 }
exit 0
