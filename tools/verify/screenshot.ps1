# screenshot.ps1 - capture the main window of a running Stet V2 process to PNG.
#
#   .\screenshot.ps1 -ProcessId 1234 -OutDir .runtime/verify/views -Name review
#   .\screenshot.ps1 -ProcessId 1234 -OutDir .runtime/verify/views -Name review -StopAfter
#
# Prints and writes a JSON record {path, bytes, sha256, width, height, title,
# captured_at} next to the PNG (same base name, .json). It records nothing when
# PrintWindow fails: a missing capture is an error, never an empty image.
# -StopAfter stops only that exact process (verified by name) once captured.

[CmdletBinding()]
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [string]$OutDir = '.runtime/verify/shots',
    [string]$Name = 'window',
    [int]$TimeoutSec = 30,
    [switch]$StopAfter
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

if ($Name -notmatch '^[A-Za-z0-9._-]+$') {
    throw "-Name must be a simple file name (letters, digits, dot, underscore, dash): '$Name'"
}
Assert-InteractiveDesktop

$outPath = Resolve-VerifyPath $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null

$process = Get-Process -Id $ProcessId -ErrorAction Stop
if ($process.ProcessName -ne 'stet-v2-desktop') {
    throw "Process $ProcessId is '$($process.ProcessName)', not the Stet desktop app. Refusing to capture or stop it."
}

try {
    $hwnd = Wait-MainWindow -Process $process -TimeoutSec $TimeoutSec
    $pngPath = Join-Path $outPath ("$Name.png")
    $shot = Save-WindowPng -Handle $hwnd -Path $pngPath
    $record = [pscustomobject]@{
        name        = $Name
        png         = $shot.path
        bytes       = $shot.bytes
        sha256      = $shot.sha256
        width       = $shot.width
        height      = $shot.height
        title       = $shot.title
        captured_at = $shot.captured_at
    }
    $record | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $outPath ("$Name.json")) -Encoding utf8
    Write-Host "[screenshot] $Name -> $pngPath ($($shot.bytes) bytes, $($shot.width)x$($shot.height))"
    $record | ConvertTo-Json -Depth 3
} finally {
    if ($StopAfter) {
        [void](Stop-AppByPid -ProcessId $ProcessId)
    }
}
