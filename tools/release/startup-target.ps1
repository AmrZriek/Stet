# Pure ownership check shared by shortcut publication and its regression test.
function Resolve-StetStartupTarget {
  param([string]$Current, [string]$DesktopPath, [string]$DistRoot)
  if ([string]::IsNullOrEmpty($Current)) { return $null }
  if ($Current -notmatch '^"([^"]+)" --start-in-tray$') {
    throw 'The existing StetV2 startup command has an unfamiliar shape; it was preserved.'
  }
  $previous = [IO.Path]::GetFullPath($Matches[1])
  $next = [IO.Path]::GetFullPath($DesktopPath)
  $prefix = [IO.Path]::GetFullPath($DistRoot).TrimEnd('\','/') + [IO.Path]::DirectorySeparatorChar
  foreach ($path in @($previous, $next)) {
    $build = Split-Path -Parent $path
    if (-not $path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
        (Split-Path -Leaf $path) -ne 'stet-v2-desktop.exe' -or
        (Split-Path -Parent $build).TrimEnd('\','/') -ine ([IO.Path]::GetFullPath($DistRoot)).TrimEnd('\','/') -or
        (Split-Path -Leaf $build) -notmatch '^build-[0-9a-f]{7,40}-[0-9]{8}T[0-9]{6}$') {
      throw 'The StetV2 startup entry does not name a known local Stet build; it was preserved.'
    }
    # Old immutable build folders may have been retired. Only an absent old folder
    # at the exact owned versioned path is recoverable without its manifest.
    if ($path -eq $previous -and $path -ne $next -and -not (Test-Path -LiteralPath $build)) { continue }
    if (-not (Test-Path -LiteralPath $path -PathType Leaf) -or
        -not (Test-Path -LiteralPath (Join-Path $build 'MANIFEST.json') -PathType Leaf)) {
      throw 'A Stet startup build is incomplete; the startup entry was preserved.'
    }
    $manifest = Get-Content -LiteralPath (Join-Path $build 'MANIFEST.json') -Raw | ConvertFrom-Json
    if ($manifest.schema -ne 1 -or $manifest.product -ne 'Stet V2' -or
        $manifest.build_id -ne (Split-Path -Leaf $build) -or
        $manifest.exe.path -ne 'stet-v2-desktop.exe' -or
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ine $manifest.exe.sha256) {
      throw 'A Stet startup artifact does not match its manifest; the startup entry was preserved.'
    }
  }
  return '"' + $next + '" --start-in-tray'
}
