<#
.SYNOPSIS
  Point the Desktop and Start-menu shortcuts at the build dist/current.json names.

.DESCRIPTION
  A published build lives in dist/build-<sha>-<stamp>/ and never moves, but the
  pointer does: publish-build.ps1 flips dist/current.json to the newest build. A
  shortcut holding a literal build path therefore starts rotting the moment the
  next build is published.

  This script reads the pointer, validates that the build is complete (the desktop
  executable and the three helper executables beside it), and writes two shortcuts
  for the current user:

    - Desktop\<Name>.lnk
    - Start Menu\Programs\<Name>.lnk

  It also retargets an existing StetV2 Windows startup command when both the old
  and new commands name versioned builds under this repo's dist directory. Existing
  executables must match their manifests; retired old folders may be missing.
  Missing/foreign registrations are preserved. It does not start
  the application, change whether startup is enabled, touch the profile, or delete anything.

.PARAMETER RepoRoot
  Repository root. Defaults to two levels above this script (tools/release/).

.PARAMETER Name
  Shortcut name without the .lnk extension. Defaults to Stet.

.PARAMETER DryRun
  Resolve and validate the pointer, print what would be written, write nothing.

.EXAMPLE
  pwsh -NoProfile -File tools/release/point-shortcuts.ps1

.EXAMPLE
  pwsh -NoProfile -File tools/release/point-shortcuts.ps1 -DryRun

.NOTES
  Exit 0 = shortcuts written (or dry run validated). 1 = validation failed.
  2 = a shortcut could not be written.
#>
[CmdletBinding()]
param(
  [string] $RepoRoot = "",
  [string] $Name = "Stet",
  [switch] $DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "startup-target.ps1")

function Fail([string]$message, [int]$code = 1) {
  [Console]::Error.WriteLine("point-shortcuts: FAILED - $message")
  exit $code
}

if ($Name -match '[\\/:*?"<>|]') {
  Fail "shortcut name '$Name' contains a path character"
}
if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
  $RepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
}
$root = (Resolve-Path -LiteralPath $RepoRoot).Path
$distRoot = Join-Path $root "dist"
$currentPath = Join-Path $distRoot "current.json"

if (-not (Test-Path -LiteralPath $currentPath -PathType Leaf)) {
  Fail "no build pointer at $currentPath; publish a build first"
}
try {
  $current = Get-Content -LiteralPath $currentPath -Raw | ConvertFrom-Json
  $schema = [int] $current.schema
  $build = [string] $current.build
  $relative = [string] $current.desktop
} catch {
  Fail "cannot read a usable pointer from $currentPath : $($_.Exception.Message)"
}
if ($schema -ne 1) {
  Fail "unsupported pointer schema $schema in $currentPath"
}
if ([string]::IsNullOrWhiteSpace($build) -or [string]::IsNullOrWhiteSpace($relative)) {
  Fail "pointer is missing build or desktop in $currentPath"
}
if (-not $relative.StartsWith("$build/", [StringComparison]::Ordinal)) {
  Fail "pointer desktop '$relative' does not belong to build '$build'"
}

$desktopPath = [System.IO.Path]::GetFullPath((Join-Path $distRoot $relative))
$distPrefix = [System.IO.Path]::GetFullPath($distRoot) + [System.IO.Path]::DirectorySeparatorChar
if (-not $desktopPath.StartsWith($distPrefix, [StringComparison]::OrdinalIgnoreCase)) {
  Fail "pointer desktop '$relative' escapes $distRoot"
}
if (-not (Test-Path -LiteralPath $desktopPath -PathType Leaf)) {
  Fail "desktop executable is missing: $desktopPath"
}
$buildDir = Split-Path -Parent $desktopPath
foreach ($helper in @("stet-v2-uia.exe", "stet-v2-clipboard.exe", "stet-v2-update.exe")) {
  if (-not (Test-Path -LiteralPath (Join-Path $buildDir $helper) -PathType Leaf)) {
    Fail "build $build is incomplete: $helper is missing beside the desktop executable"
  }
}

$shortcutPaths = @(
  (Join-Path ([Environment]::GetFolderPath("Desktop")) "$Name.lnk"),
  (Join-Path ([Environment]::GetFolderPath("Programs")) "$Name.lnk")
)
foreach ($path in $shortcutPaths) {
  $parent = Split-Path -Parent $path
  if (-not (Test-Path -LiteralPath $parent -PathType Container)) {
    Fail "shortcut folder does not exist: $parent"
  }
}

"point-shortcuts"
"repository: $root"
"build:      $build"
"target:     $desktopPath"
"working:    $buildDir"
""

$startupKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$startupEntry = Get-ItemProperty -LiteralPath $startupKey -Name StetV2 -ErrorAction SilentlyContinue
$startupPrevious = if ($null -ne $startupEntry) { $startupEntry.StetV2 } else { $null }
$startupApprovalKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$startupApprovalWarning = $null
if ($null -ne $startupPrevious) {
  $approvalItem = Get-Item -LiteralPath $startupApprovalKey -ErrorAction SilentlyContinue
  if ($null -ne $approvalItem -and ($approvalItem.GetValueNames() -contains 'StetV2')) {
    $approvalKind = $approvalItem.GetValueKind('StetV2')
    if ($approvalKind -ne [Microsoft.Win32.RegistryValueKind]::Binary) {
      $startupApprovalWarning = 'StetV2 has an unfamiliar registry value type under StartupApproved\Run; Windows may not auto-start Stet.'
    } else {
      $rawApproval = $approvalItem.GetValue('StetV2')
      if ($null -eq $rawApproval -or $rawApproval.Length -eq 0) {
        $startupApprovalWarning = 'StetV2 has an empty StartupApproved\Run entry; Windows may not auto-start Stet.'
      } elseif (([byte]$rawApproval[0] -band 1) -eq 1) {
        $startupApprovalWarning = 'StetV2 is disabled in Windows Startup Apps (HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run\StetV2). Windows will not auto-start Stet at sign-in until re-enabled in Task Manager, Windows Settings > Apps > Startup, or Stet''s Start with Windows toggle.'
      }
    }
  }
}
$startupNext = $null
if ($null -ne $startupPrevious) {
  try {
    if ((Get-Item -LiteralPath $startupKey).GetValueKind('StetV2') -ne [Microsoft.Win32.RegistryValueKind]::String) {
      throw 'StetV2 has an unfamiliar registry value type; it was preserved.'
    }
    $startupNext = Resolve-StetStartupTarget $startupPrevious $desktopPath $distRoot
  } catch {
    Write-Warning $_.Exception.Message
  }
}
if ($DryRun) {
  foreach ($path in $shortcutPaths) { "[dry run] would write $path" }
  if ($null -ne $startupNext -and $startupNext -cne $startupPrevious) {
    "[dry run] would retarget the existing StetV2 startup command to $startupNext"
  }
  if ($null -ne $startupApprovalWarning) {
    Write-Warning $startupApprovalWarning
  }
  exit 0
}

$shell = New-Object -ComObject WScript.Shell
foreach ($path in $shortcutPaths) {
  try {
    $shortcut = $shell.CreateShortcut($path)
    $shortcut.TargetPath = $desktopPath
    $shortcut.WorkingDirectory = $buildDir
    $shortcut.Arguments = ""
    $shortcut.IconLocation = "$desktopPath,0"
    $shortcut.Description = "Stet ($build)"
    $shortcut.Save()
  } catch {
    Fail "cannot write $path : $($_.Exception.Message)" 2
  }
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
    Fail "shortcut was not created: $path" 2
  }
  "[ok] $path"
}
""
"both shortcuts now launch $desktopPath"
if ($null -ne $startupNext -and $startupNext -cne $startupPrevious) {
  $observed = (Get-ItemProperty -LiteralPath $startupKey -Name StetV2 -ErrorAction Stop).StetV2
  if ($observed -cne $startupPrevious) { Fail 'StetV2 startup changed during publication; it was preserved.' 2 }
  Set-ItemProperty -LiteralPath $startupKey -Name StetV2 -Value $startupNext -Type String
  $observed = (Get-ItemProperty -LiteralPath $startupKey -Name StetV2 -ErrorAction Stop).StetV2
  if ($observed -cne $startupNext) { Fail 'StetV2 startup readback did not match the selected build.' 2 }
  '[ok] the existing StetV2 startup entry now uses the same build'
}
if ($null -ne $startupApprovalWarning) {
  Write-Warning $startupApprovalWarning
}
