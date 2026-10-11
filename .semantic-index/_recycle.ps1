Add-Type -AssemblyName Microsoft.VisualBasic
$ok=0; $err=0
$paths = Get-Content -LiteralPath 'D:\Projects\Software\Stet v2\.semantic-index\_recycle_list.txt' -Encoding UTF8
foreach ($p in $paths) {
  if ([string]::IsNullOrWhiteSpace($p)) { continue }
  try {
    [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p,'OnlyErrorDialogs','SendToRecycleBin')
    $ok++
  } catch { $err++; Write-Output ('ERR ' + $p) }
}
Write-Output ('RECYCLED ' + $ok + ' ERRORS ' + $err)
