# Check line 371 in git commit c7fea05
$filesInCommit = git ls-tree -r --name-only c7fea05 crates/ | Where-Object { $_ -like "*.rs" }

$candidates = @()
foreach ($f in $filesInCommit) {
    $content = git show "c7fea05:$f" 2>$null
    if ($content) {
        $lines = $content -split "`r?`n"
        if ($lines.Count -ge 371) {
            $line371 = $lines[370]
            # Context around line 371
            $start = [Math]::Max(0, 365)
            $end = [Math]::Min($lines.Count - 1, 375)
            $ctx = ($lines[$start..$end]) -join "`n"
            
            # Now get line 371 at 844e6d9
            $contentHead = git show "844e6d9:$f" 2>$null
            $line371Head = "FILE_NOT_IN_HEAD"
            $ctxHead = ""
            if ($contentHead) {
                $linesHead = $contentHead -split "`r?`n"
                if ($linesHead.Count -ge 371) {
                    $line371Head = $linesHead[370]
                    $ctxHead = ($linesHead[$start..$end]) -join "`n"
                } else {
                    $line371Head = "LESS_THAN_371_LINES"
                }
            }
            
            $candidates += [PSCustomObject]@{
                Path = $f
                Line371_c7fea05 = $line371.Trim()
                Line371_844e6d9 = $line371Head.Trim()
                Context_c7fea05 = $ctx
                Context_844e6d9 = $ctxHead
            }
        }
    }
}

Write-Host "Total candidates in c7fea05: $($candidates.Count)"

# Filter for anything that could PANIC: unwrap, expect, panic!, index, slice, division, etc.
$panicking = $candidates | Where-Object { 
    $_.Context_c7fea05 -match "unwrap|expect|panic|\[|lock|send|recv" -or
    $_.Context_844e6d9 -match "unwrap|expect|panic|\[|lock|send|recv"
}

Write-Host "Candidates with potential panic operations around line 371: $($panicking.Count)"
$panicking | Select-Object Path, Line371_c7fea05, Line371_844e6d9 | Format-Table -AutoSize
