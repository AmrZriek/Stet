$files = Get-ChildItem -Path "crates" -Filter "*.rs" -Recurse

$results = foreach ($f in $files) {
    $lines = Get-Content $f.FullName
    if ($lines.Count -ge 371) {
        $idx = 370 # line 371
        $start = [Math]::Max(0, $idx - 5)
        $end = [Math]::Min($lines.Count - 1, $idx + 5)
        $window = $lines[$start..$end] -join "`n"
        
        # Check if line 371 itself or the statement containing line 371 has unwrap, expect, [], panic, etc.
        $line = $lines[$idx]
        [PSCustomObject]@{
            File = $f.FullName.Substring((Get-Location).Path.Length + 1)
            Line371 = $line
            Window = $window
        }
    }
}

foreach ($r in $results) {
    if ($r.Window -match "unwrap|expect|panic!|todo!|unreachable!|assert!|/ 0|\[.*\]") {
        Write-Host "=== FILE: $($r.File) ==="
        Write-Host "Line 371: $($r.Line371)"
        Write-Host "--- Window (366-376) ---"
        Write-Host $r.Window
        Write-Host ""
    }
}
