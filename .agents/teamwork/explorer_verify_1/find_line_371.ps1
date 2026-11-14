$files = Get-ChildItem -Path "crates" -Filter "*.rs" -Recurse

$results = foreach ($f in $files) {
    $lines = Get-Content $f.FullName
    if ($lines.Count -ge 371) {
        $line371 = $lines[370] # 0-indexed, so 370 is line 371
        # Also grab context: lines 369-373 (indices 368 to 372)
        $context = ($lines[368..[Math]::Min($lines.Count - 1, 373)]) -join " | "
        [PSCustomObject]@{
            RelativePath = $f.FullName.Substring((Get-Location).Path.Length + 1)
            TotalLines = $lines.Count
            Line371 = $line371.Trim()
            Context = $context
        }
    }
}

Write-Host "Total .rs files with >= 371 lines: $($results.Count)"
$results | Select-Object RelativePath, Line371 | Format-Table -AutoSize
