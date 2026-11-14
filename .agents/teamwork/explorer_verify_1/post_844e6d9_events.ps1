$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$dto = [System.DateTimeOffset]::Parse('2026-11-08T18:53:28Z')
$buildUnixMs = $dto.ToUnixTimeMilliseconds()

$events = Get-Content $eventsPath | ForEach-Object { ConvertFrom-Json $_ }
$after = $events | Where-Object { $_.counts.unix_ms -ge $buildUnixMs }

$after | ForEach-Object {
    $time = [DateTimeOffset]::FromUnixTimeMilliseconds($_.counts.unix_ms).ToString("yyyy-MM-dd HH:mm:ss UTC")
    [PSCustomObject]@{
        Time = $time
        Event = $_.event
        Outcome = $_.outcome
        Reason = $_.reason
        PID = $_.counts.pid
        ElapsedMs = $_.durations_ms.elapsed
        Counts = ($_.counts | ConvertTo-Json -Compress)
    }
} | Format-Table -AutoSize
