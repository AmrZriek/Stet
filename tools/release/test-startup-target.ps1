$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/startup-target.ps1"
$root = Join-Path $env:LOCALAPPDATA ('Temp/stet-startup-target-' + [Guid]::NewGuid().ToString('N'))
$dist = Join-Path $root 'dist'
$paths = @('build-1234567-20261107T100000', 'build-abcdef0-20261108T100000') | ForEach-Object {
  $build = Join-Path $dist $_
  New-Item -ItemType Directory -Path $build -Force | Out-Null
  $exe = Join-Path $build 'stet-v2-desktop.exe'
  Set-Content -LiteralPath $exe -Value $_
  @{schema=1;product='Stet V2';build_id=$_;exe=@{path='stet-v2-desktop.exe';sha256=(Get-FileHash $exe -Algorithm SHA256).Hash}} |
    ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $build 'MANIFEST.json')
  $exe
}
function Assert-Equal($actual, $expected) { if ($actual -cne $expected) { throw "Expected '$expected', received '$actual'" } }
$old = '"' + $paths[0] + '" --start-in-tray'
$expected = '"' + $paths[1] + '" --start-in-tray'
Assert-Equal (Resolve-StetStartupTarget $old $paths[1] $dist) $expected
Assert-Equal (Resolve-StetStartupTarget $expected $paths[1] $dist) $expected
Assert-Equal (Resolve-StetStartupTarget '' $paths[1] $dist) $null
$missing = '"' + (Join-Path $dist 'build-7654321-20261027T100000/stet-v2-desktop.exe') + '" --start-in-tray'
Assert-Equal (Resolve-StetStartupTarget $missing $paths[1] $dist) $expected
foreach ($foreign in @('"C:\Other\stet-v2-desktop.exe" --start-in-tray',
  ('"' + $paths[0] + '" --other-argument'),
  ('"' + $paths[0] + '" --start-in-tray & untrusted'))) {
  $refused = $false
  try { Resolve-StetStartupTarget $foreign $paths[1] $dist | Out-Null } catch { $refused = $true }
  if (-not $refused) { throw 'A foreign startup command was accepted.' }
}
Add-Content -LiteralPath $paths[0] -Value 'changed'
$refused = $false
try { Resolve-StetStartupTarget $old $paths[1] $dist | Out-Null } catch { $refused = $true }
if (-not $refused) { throw 'A changed executable was accepted.' }
'PASS: known Stet startup builds retarget; disabled, foreign and changed entries are preserved.'
