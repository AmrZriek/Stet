$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$events = Get-Content $eventsPath | ForEach-Object { ConvertFrom-Json $_ }

$captureOps = @()
$currentOp = $null

for ($i = 0; $i -lt $events.Count; $i++) {
    $e = $events[$i]
    if ($e.event -eq "operation_started" -and ($e.reason -eq "capture" -or $e.reason -eq "load_on_capture")) {
        $currentOp = [PSCustomObject]@{
            StartIndex = $i
            StartEvent = $e
            SubEvents = @()
            EndEvent = $null
        }
    } elseif ($currentOp -ne $null) {
        if ($e.event -eq "operation_finished" -and ($e.reason -eq "capture" -or $e.reason -eq "load_on_capture")) {
            $currentOp.EndEvent = $e
            $captureOps += $currentOp
            $currentOp = $null
        } else {
            $currentOp.SubEvents += $e
        }
    }
}

Write-Host "Total capture operations paired: $($captureOps.Count)"

$failedOps = $captureOps | Where-Object { $_.EndEvent.outcome -eq "failed" }
Write-Host "Total failed capture operations: $($failedOps.Count)"

$categories = @{}
foreach ($op in $failedOps) {
    $subEventSummaries = ($op.SubEvents | ForEach-Object { "$($_.event):$($_.outcome):$($_.reason)" }) -join "; "
    if ($subEventSummaries -eq "") {
        # Check if duration is 0, what was the reason?
        $key = "NO_INTERMEDIATE_EVENT (elapsed: $($op.EndEvent.durations_ms.elapsed)ms)"
    } else {
        $key = $subEventSummaries
    }
    if (-not $categories.ContainsKey($key)) {
        $categories[$key] = 0
    }
    $categories[$key]++
}

$categories.GetEnumerator() | Sort-Object Value -Descending | Format-Table -AutoSize
