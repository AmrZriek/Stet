$crates = Get-ChildItem 'C:\Users\Amrzr\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f' | Where-Object { $_.Name -match 'tauri|tao|wry|muda|tray' }

foreach ($c in $crates) {
    $rsFiles = Get-ChildItem -Path $c.FullName -Filter "*.rs" -Recurse
    foreach ($f in $rsFiles) {
        $lines = Get-Content $f.FullName
        if ($lines.Count -ge 371) {
            $line371 = $lines[370] # 0-indexed
            if ($line371 -match "unwrap|expect|panic|assert") {
                Write-Host "=== MATCH in $($c.Name): $($f.FullName.Substring($c.FullName.Length + 1)) ==="
                Write-Host "Line 371: $($line371.Trim())"
                $start = [Math]::Max(0, 365)
                $end = [Math]::Min($lines.Count - 1, 375)
                for ($i = $start; $i -le $end; $i++) {
                    Write-Host "  $($i+1): $($lines[$i])"
                }
                Write-Host ""
            }
        }
    }
}
