# Row profile of dark/blue pixels in an image: used to compare rendered text
# size and presence of bottom chrome between screenshots (P0-04 failure B).
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [int]$X0 = 0,
    [int]$X1 = 0,        # 0 = full width
    [int]$Step = 4,
    [string]$Mode = "dark" # dark | blue
)
Add-Type -AssemblyName System.Drawing
$bmp = [System.Drawing.Bitmap]::FromFile((Resolve-Path $Path))
$x1 = if ($X1 -le 0) { $bmp.Width - 1 } else { $X1 }
"image=" + $Path + " " + $bmp.Width + "x" + $bmp.Height + " scan x=[" + $X0 + "," + $x1 + "] mode=" + $Mode
for ($y = 0; $y -lt $bmp.Height; $y += $Step) {
    $n = 0; $xmin = [int]::MaxValue; $xmax = -1
    for ($x = $X0; $x -le $x1; $x += 2) {
        $c = $bmp.GetPixel($x, $y)
        $lum = 0.299 * $c.R + 0.587 * $c.G + 0.114 * $c.B
        $hit = if ($Mode -eq "blue") {
            ($c.B -gt 120 -and ($c.B - $c.R) -gt 40 -and $c.G -lt 160)
        } else {
            ($lum -lt 128)
        }
        if ($hit) { $n++; if ($x -lt $xmin) { $xmin = $x }; if ($x -gt $xmax) { $xmax = $x } }
    }
    if ($n -gt 3) { "y={0,4} n={1,4} x={2}..{3}" -f $y, $n, $xmin, $xmax }
}
$bmp.Dispose()
