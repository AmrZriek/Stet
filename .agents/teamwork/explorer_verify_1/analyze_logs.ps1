$dto = [System.DateTimeOffset]::Parse('2026-11-08T18:53:28Z')
$buildUnixMs = $dto.ToUnixTimeMilliseconds()
Write-Host "Build cutoff unix ms: $buildUnixMs"

$eventsPath = "$env:LOCALAPPDATA\Stet\V2\logs\events.jsonl"
$events = Get-Content $eventsPath | ForEach-Object { ConvertFrom-Json $_ }
Write-Host "Total events: $($events.Count)"

$before = $events | Where-Object { $_.counts.unix_ms -lt $buildUnixMs }
$after = $events | Where-Object { $_.counts.unix_ms -ge $buildUnixMs }

Write-Host "Events before build 844e6d9: $($before.Count)"
Write-Host "Events after build 844e6d9: $($after.Count)"

Write-Host "`n=== BEFORE BUILD 844e6d9 ==="
$before | Group-Object event, outcome, reason | Select-Object Count, Name | Sort-Object Count -Descending | Format-Table -AutoSize

Write-Host "`n=== AFTER BUILD 844e6d9 ==="
$after | Group-Object event, outcome, reason | Select-Object Count, Name | Sort-Object Count -Descending | Format-Table -AutoSize
