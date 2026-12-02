<#
.SYNOPSIS
Read-only live triage snapshot for Stet V2 desktop, UIA sidecar, llama-server, GPU VRAM, and telemetry logs.
#>
[CmdletBinding()]
param(
  [int]$Hours = 24,
  [int]$EventsTail = 25,
  [int]$CorrectionsTail = 5,
  [switch]$IncludeText
)
$ErrorActionPreference = 'Stop'

function Read-SharedLines([string]$Path) {
  $lines = [System.Collections.Generic.List[string]]::new()
  $stream = [System.IO.File]::Open(
    $Path,
    [System.IO.FileMode]::Open,
    [System.IO.FileAccess]::Read,
    ([System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete)
  )
  try {
    $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8, $true)
    try {
      while ($null -ne ($line = $reader.ReadLine())) {
        $lines.Add($line)
      }
    } finally {
      $reader.Dispose()
    }
  } finally {
    $stream.Dispose()
  }
  return $lines.ToArray()
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$v2Dir = Join-Path $env:LOCALAPPDATA 'Stet\V2'
$logDir = Join-Path $v2Dir 'logs'

Write-Output '=== LIVE PROCESSES & SHA-256 ==='
$liveProcs = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(stet-v2-|llama)' })
$desktopPids = @($liveProcs | Where-Object { $_.Name -eq 'stet-v2-desktop' } | ForEach-Object { $_.Id })
if ($liveProcs.Count -eq 0) {
  Write-Output 'No stet-v2-* or llama processes running.'
} else {
  $liveProcs | ForEach-Object {
    $hash = if ($_.Path -and (Test-Path -LiteralPath $_.Path)) {
      (Get-FileHash -LiteralPath $_.Path -Algorithm SHA256).Hash.ToLowerInvariant()
    } else { 'N/A' }
    [PSCustomObject]@{
      Name      = $_.Name
      Id        = $_.Id
      StartTime = $_.StartTime.ToString('yyyy-MM-dd HH:mm:ss')
      Path      = $_.Path
      SHA256    = $hash
    }
  } | Format-Table -AutoSize
}

if ($desktopPids.Count -gt 0) {
  $wvChildren = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $desktopPids -contains $_.ParentProcessId })
  if ($wvChildren.Count -gt 0) {
    Write-Output "WebView2 browser PIDs under stet-v2-desktop: $(($wvChildren | ForEach-Object { $_.ProcessId }) -join ', ')"
  }
}

$distPtr = Join-Path $repoRoot 'dist\current.json'
Write-Output '=== STAGED dist/current.json ==='
if (Test-Path -LiteralPath $distPtr) {
  $ptr = Get-Content -LiteralPath $distPtr -Raw | ConvertFrom-Json
  Write-Output "build=$($ptr.build) commit=$($ptr.commit) desktop=$($ptr.desktop) built_at=$($ptr.built_at)"
} else {
  Write-Output 'dist/current.json not present'
}

Write-Output "`n=== NVIDIA GPU & COMPUTE APPS ==="
$nvidia = Get-Command nvidia-smi.exe -CommandType Application -ErrorAction SilentlyContinue
if ($nvidia) {
  & $nvidia.Path --query-gpu=name,memory.total,memory.used,memory.free --format=csv
  $apps = & $nvidia.Path --query-compute-apps=pid,process_name,used_memory --format=csv,noheader 2>$null
  $llamaPids = @($liveProcs | Where-Object { $_.Name -eq 'llama' } | ForEach-Object { [string]$_.Id })
  if ($llamaPids.Count -gt 0) {
    foreach ($lp in $llamaPids) {
      $hit = $apps | Where-Object { $_ -match "^\s*$lp\s*," }
      if ($hit) { Write-Output "CUDA compute active for llama PID ${lp}: $hit" }
      else { Write-Output "WARNING: llama PID $lp NOT registered as an NVIDIA compute app!" }
    }
  }
} else {
  Write-Output 'nvidia-smi not found'
}

Write-Output "`n=== LOG FILES ($logDir) ==="
if (Test-Path -LiteralPath $logDir) {
  Get-ChildItem -LiteralPath $logDir -File | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
} else {
  Write-Output "Missing log directory: $logDir"
}

$eventsPath = Join-Path $logDir 'events.jsonl'
if (Test-Path -LiteralPath $eventsPath) {
  $allEvents = @(Read-SharedLines $eventsPath | ForEach-Object {
    try { $_ | ConvertFrom-Json } catch { $null }
  } | Where-Object { $_ -ne $null })

  Write-Output "=== LAST $EventsTail NON-CUDA_RECHECK EVENTS ==="
  $allEvents | Where-Object { $_.event -ne 'cuda_recheck' } | Select-Object -Last $EventsTail | ForEach-Object {
    $ms = $_.counts.unix_ms
    $dt = if ($ms) { [DateTimeOffset]::FromUnixTimeMilliseconds([long]$ms).ToLocalTime().ToString('yyyy-MM-dd HH:mm:ss.fff') } else { '?' }
    $stageKeys = @()
    if ($_.counts) {
      $stageKeys = @($_.counts.PSObject.Properties | Where-Object { $_.Name -like 'stage_*' } | ForEach-Object { $_.Name })
    }
    $ct = if ($_.counts.uia_control_type) { " ct=$($_.counts.uia_control_type)" } else { '' }
    $st = if ($stageKeys.Count -gt 0) { " stage=$($stageKeys -join ',')" } else { '' }
    "$dt | pid=$($_.counts.pid) | $($_.event) | $($_.outcome) | reason=$($_.reason)$ct$st | dur=$($_.durations_ms.elapsed)ms"
  }

  $refusals = @($allEvents | Where-Object { $_.event -eq 'capture_refused' })
  if ($refusals.Count -gt 0) {
    Write-Output "`n=== capture_refused SUMMARY ==="
    $refusals | ForEach-Object {
      $ct = if ($_.counts.uia_control_type) { "ct=$($_.counts.uia_control_type)" } else { 'ct=-' }
      $stages = @($_.counts.PSObject.Properties | Where-Object { $_.Name -like 'stage_*' } | ForEach-Object { $_.Name })
      $st = if ($stages.Count -gt 0) { " ($($stages -join ','))" } else { '' }
      "$($_.reason) [$ct]$st"
    } | Group-Object | Sort-Object Count -Descending | Select-Object Count, Name | Format-Table -AutoSize
  }
}

$corrPath = Join-Path $logDir 'corrections.jsonl'
if (Test-Path -LiteralPath $corrPath) {
  Write-Output "=== LAST $CorrectionsTail CORRECTIONS ==="
  Read-SharedLines $corrPath | Select-Object -Last $CorrectionsTail | ForEach-Object {
    try {
      $c = $_ | ConvertFrom-Json
      $dt = [DateTimeOffset]::FromUnixTimeSeconds([long]$c.ts).ToLocalTime().ToString('yyyy-MM-dd HH:mm:ss')
      $adapter = if ($c.evidence -and $c.evidence.adapter) { $c.evidence.adapter } else { '-' }
      $chunks = if ($c.evidence -and $c.evidence.chunk_reports) { $c.evidence.chunk_reports.Count } else { 0 }
      $hw = if ($c.hardware -and $c.hardware.placement) { "$($c.hardware.placement) gpu=$($c.hardware.live_gpu_active)" } else { '-' }
      $origLen = if ($c.original) { $c.original.Length } else { 0 }
      $line = "$dt | job=$($c.job) | $($c.outcome) | orig=${origLen}c | adapter=$adapter ($chunks chunks) | hw=[$hw] | reason=$($c.reason)"
      if ($IncludeText -and $c.original) { "$line`n  orig: $($c.original)" } else { $line }
    } catch {
      'Malformed corrections.jsonl line'
    }
  }
}

$panicPath = Join-Path $logDir 'panic.log'
if (Test-Path -LiteralPath $panicPath) {
  Write-Output "`n=== panic.log ==="
  Read-SharedLines $panicPath | ForEach-Object {
    if ($_ -match '^\[(\d+)\]\s*(.*)$') {
      $dt = [DateTimeOffset]::FromUnixTimeSeconds([long]$Matches[1]).ToLocalTime().ToString('yyyy-MM-dd HH:mm:ss')
      "$dt | $($Matches[2])"
    } else { $_ }
  }
}

Write-Output "`n=== WINDOWS APPLICATION CRASH/HANG EVENTS (last ${Hours}h) ==="
$appEvents = @(Get-WinEvent -FilterHashtable @{LogName='Application'; Id=1000,1002; StartTime=(Get-Date).AddHours(-$Hours)} -ErrorAction SilentlyContinue |
  Where-Object { $_.Message -match 'stet|llama|WebView' } |
  Select-Object -First 10 TimeCreated, Id, ProviderName, @{N='Msg';E={$_.Message.Substring(0, [Math]::Min(240, $_.Message.Length))}})
if ($appEvents.Count -eq 0) {
  Write-Output "No Application 1000/1002 crash/hang events for stet/llama/WebView in last ${Hours}h."
} else {
  $appEvents | Format-List
}
