$start = [System.DateTimeOffset]::Parse('2026-10-30T22:35:00Z').LocalDateTime
$end = [System.DateTimeOffset]::Parse('2026-10-30T22:40:00Z').LocalDateTime
Write-Host "Checking System and Application logs between $start and $end"

$appEvents = Get-WinEvent -FilterHashtable @{LogName='System'; StartTime=$start; EndTime=$end} -ErrorAction SilentlyContinue
if ($appEvents) {
    Write-Host "Found $($appEvents.Count) System events:"
    $appEvents | Select-Object TimeCreated, ProviderName, Id, Message | Format-Table -AutoSize
} else {
    Write-Host "No System events found in window."
}
