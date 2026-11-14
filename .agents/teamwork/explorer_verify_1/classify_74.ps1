$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$events = Get-Content $eventsPath | ForEach-Object { ConvertFrom-Json $_ }

$dto = [System.DateTimeOffset]::Parse('2026-11-08T18:53:28Z')
$buildUnixMs = $dto.ToUnixTimeMilliseconds()

$classified = @()

for ($i = 0; $i -lt $events.Count; $i++) {
    $e = $events[$i]
    if ($e.event -eq "operation_finished" -and $e.outcome -eq "failed" -and $e.reason -eq "capture") {
        $idx = $i
        $prev1 = if ($idx -gt 0) { $events[$idx - 1] } else { $null }
        $prev2 = if ($idx -gt 1) { $events[$idx - 2] } else { $null }
        
        $timing = if ($e.counts.unix_ms -ge $buildUnixMs) { "POST-844e6d9" } else { "PRE-844e6d9" }
        
        $category = "UNKNOWN"
        $detail = ""

        if ($prev1.event -eq "capture_refused") {
            $category = "Native Capture Refusal"
            $detail = $prev1.reason
        } elseif ($prev1.event -eq "correction_failed") {
            $category = "Correction Pipeline Failure"
            $detail = $prev1.reason
        } elseif ($prev2.event -eq "capture_refused") {
            $category = "Native Capture Refusal (prev-2)"
            $detail = $prev2.reason
        } elseif ($prev2.event -eq "correction_failed") {
            $category = "Correction Pipeline Failure (prev-2)"
            $detail = $prev2.reason
        } elseif ($e.durations_ms.elapsed -le 2) {
            $category = "Model Not Ready / Unloaded (Key pressed while backend unready)"
            $detail = "Rapid shortcut trigger while backend != Ready (elapsed $($e.durations_ms.elapsed)ms, PID $($e.counts.pid))"
        }

        $classified += [PSCustomObject]@{
            Index = $idx
            Timing = $timing
            PID = $e.counts.pid
            UnixMs = $e.counts.unix_ms
            Category = $category
            Detail = $detail
            Elapsed = $e.durations_ms.elapsed
        }
    }
}

Write-Host "Total classified: $($classified.Count)"
Write-Host "`n=== CLASSIFICATION SUMMARY (ALL 74 FAILED CAPTURES) ==="
$classified | Group-Object Category, Detail | Select-Object Count, Name | Sort-Object Count -Descending | Format-Table -AutoSize

Write-Host "`n=== BY TIMING (PRE vs POST 844e6d9) ==="
$classified | Group-Object Timing, Category | Select-Object Count, Name | Sort-Object Count -Descending | Format-Table -AutoSize

Write-Host "`n=== POST-844e6d9 FAILED CAPTURE EVENTS (ALL 7) ==="
$classified | Where-Object { $_.Timing -eq "POST-844e6d9" } | Format-Table -AutoSize
