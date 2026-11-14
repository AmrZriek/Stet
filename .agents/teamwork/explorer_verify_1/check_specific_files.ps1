$files = @(
    'crates/stet-native/src/transaction.rs',
    'crates/stet-native/src/sidecar.rs',
    'crates/stet-native/src/token.rs',
    'crates/stet-native/src/clip.rs',
    'crates/stet-native/src/clip_materialize.rs',
    'crates/stet-engine/src/process.rs',
    'crates/stet-engine/src/lib.rs',
    'crates/stet-engine/src/hardware.rs',
    'crates/stet-store/src/diagnostics.rs',
    'crates/stet-store/src/atomic.rs',
    'crates/stet-desktop/src/hotkeys.rs',
    'crates/stet-desktop/src/tray.rs',
    'crates/stet-desktop/src/state.rs',
    'crates/stet-desktop/src/models.rs',
    'crates/stet-desktop/src/main.rs'
)
foreach ($f in $files) {
    if (Test-Path $f) {
        $lines = Get-Content $f
        if ($lines.Count -ge 371) {
            Write-Host "=== FILE: $f ==="
            $start = [Math]::Max(0, 365)
            $end = [Math]::Min($lines.Count - 1, 375)
            for ($i = $start; $i -le $end; $i++) {
                $marker = if ($i -eq 370) { "--> 371:" } else { "    $($i+1):" }
                Write-Host "$marker $($lines[$i])"
            }
            Write-Host ""
        }
    }
}
