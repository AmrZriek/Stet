$diffFiles = git diff --name-only c7fea05 844e6d9 crates/ | Where-Object { $_ -like "*.rs" }

$allFiles = Get-ChildItem -Path "crates" -Filter "*.rs" -Recurse | ForEach-Object {
    $_.FullName.Substring((Get-Location).Path.Length + 1).Replace('\', '/')
}

$unchangedFilesWithLine371 = @()
foreach ($f in $allFiles) {
    if ($diffFiles -notcontains $f) {
        $lines = Get-Content $f
        if ($lines.Count -ge 371) {
            $unchangedFilesWithLine371 += [PSCustomObject]@{
                Path = $f
                TotalLines = $lines.Count
                Line371 = $lines[370].Trim()
            }
        }
    }
}

Write-Host "Unchanged .rs files with line 371 between c7fea05 and 844e6d9: $($unchangedFilesWithLine371.Count)"
$unchangedFilesWithLine371 | Format-Table -AutoSize
