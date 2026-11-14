$correctionsPath = "$env:LOCALAPPDATA\Stet\V2\logs\corrections.jsonl"
$lines = Get-Content $correctionsPath
$records = $lines | ForEach-Object { ConvertFrom-Json $_ }

$dto = [System.DateTimeOffset]::Parse('2026-11-08T18:53:28Z')
$buildUnixMs = $dto.ToUnixTimeMilliseconds()

$before = $records | Where-Object { $_.timestamp_unix_ms -lt $buildUnixMs }
$after = $records | Where-Object { $_.timestamp_unix_ms -ge $buildUnixMs }

Write-Host "Total corrections.jsonl records: $($records.Count)"
Write-Host "Records before 844e6d9: $($before.Count)"
Write-Host "Records after 844e6d9: $($after.Count)"

Write-Host "`n=== BEFORE 844e6d9 OUTCOMES ==="
$before | Group-Object outcome, rejection_reason | Select-Object Count, Name | Format-Table -AutoSize

Write-Host "`n=== AFTER 844e6d9 OUTCOMES ==="
$after | Group-Object outcome, rejection_reason | Select-Object Count, Name | Format-Table -AutoSize
