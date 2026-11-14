$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$events = Get-Content $eventsPath | ForEach-Object { ConvertFrom-Json $_ }

# Find all 74 operation_finished failed capture events
$allFailedCaptures = @()
for ($i = 0; $i -lt $events.Count; $i++) {
    $e = $events[$i]
    if ($e.event -eq "operation_finished" -and $e.outcome -eq "failed" -and $e.reason -eq "capture") {
        $allFailedCaptures += [PSCustomObject]@{
            Index = $i
            Event = $e
        }
    }
}

Write-Host "Total all failed captures: $($allFailedCaptures.Count)"

$results = foreach ($item in $allFailedCaptures) {
    $idx = $item.Index
    $e = $item.Event
    $prev1 = if ($idx -gt 0) { $events[$idx - 1] } else { $null }
    $prev2 = if ($idx -gt 1) { $events[$idx - 2] } else { $null }
    $next1 = if ($idx + 1 -lt $events.Count) { $events[$idx + 1] } else { $null }

    $prevSummary = "$($prev2.event):$($prev2.outcome):$($prev2.reason) -> $($prev1.event):$($prev1.outcome):$($prev1.reason)"
    $nextSummary = "$($next1.event):$($next1.outcome):$($next1.reason)"

    [PSCustomObject]@{
        Index = $idx
        Elapsed = $e.durations_ms.elapsed
        UnixMs = $e.counts.unix_ms
        PID = $e.counts.pid
        Prev = $prevSummary
        Next = $nextSummary
    }
}
$results | Format-Table -AutoSize
