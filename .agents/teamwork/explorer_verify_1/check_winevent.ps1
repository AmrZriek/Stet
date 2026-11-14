$start = [System.DateTimeOffset]::Parse('2026-11-08T19:30:00Z').LocalDateTime
$end = [System.DateTimeOffset]::Parse('2026-11-08T19:40:00Z').LocalDateTime
Write-Host "Checking System and Application logs between $start and $end"

$appEvents = Get-WinEvent -FilterHashtable @{LogName='Application'; StartTime=$start; EndTime=$end} -ErrorAction SilentlyContinue
if ($appEvents) {
    Write-Host "Found $($appEvents.Count) Application events:"
    $appEvents | Select-Object TimeCreated, ProviderName, Id, Message | Format-Table -AutoSize
} else {
    Write-Host "No Application events found in window."
}

$sysEvents = Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=$start; EndTime=$end} -ErrorAction SilentlyContinue
if ($sysEvents) {
    Write-Host "Found $($sysEvents.Count) System events:"
    $sysEvents | Select-Object TimeCreated, ProviderName, Id, Message | Format-Table -AutoSize
} else {
    Write-Host "No System events found in window."
}
