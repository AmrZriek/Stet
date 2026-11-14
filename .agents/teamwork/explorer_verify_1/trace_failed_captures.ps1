$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$rawLines = Get-Content $eventsPath
$events = $rawLines | ForEach-Object { ConvertFrom-Json $_ }

Write-Host "Total raw lines: $($rawLines.Count)"

$failedCaptures = @()
for ($i = 0; $i -lt $events.Count; $i++) {
    $e = $events[$i]
    if ($e.event -eq "operation_finished" -and $e.outcome -eq "failed" -and $e.reason -eq "capture") {
        # Collect preceding events in the same operation window (up to 5 events back)
        $start = [Math]::Max(0, $i - 5)
        $preceding = @()
        for ($j = $start; $j -lt $i; $j++) {
            $prev = $events[$j]
            $preceding += "$($prev.event):$($prev.outcome):$($prev.reason)"
        }
        $failedCaptures += [PSCustomObject]@{
            Index = $i
            UnixMs = $e.counts.unix_ms
            ElapsedMs = $e.durations_ms.elapsed
            Preceding = ($preceding -join " <- ")
        }
    }
}

Write-Host "Total operation_finished: capture, failed: $($failedCaptures.Count)"
$failedCaptures | Group-Object Preceding | Select-Object Count, Name | Sort-Object Count -Descending | Format-Table -AutoSize
