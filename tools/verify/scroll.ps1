# scroll.ps1 - scroll a running app window's content with UI Automation.
#
# Runs under WINDOWS POWERSHELL 5.1 (the UIAutomationClient assemblies are
# .NET Framework); call it as:
#   powershell.exe -NoProfile -File tools/verify/scroll.ps1 -ProcessId <pid> -Increments 2
#
# This is the approved interaction fallback (Lead decision): it uses the UIA
# ScrollPattern on an element INSIDE the window this harness launched. It never
# sends synthetic input, never uses SendInput, and never touches another
# application's window. Output is JSON describing exactly what was scrolled, so
# a scrolled screenshot can be labelled as automation-assisted.

param(
    [Parameter(Mandatory)][int]$ProcessId,
    [int]$Increments = 1,
    [ValidateSet('Down', 'Up')][string]$Direction = 'Down'
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$process = Get-Process -Id $ProcessId -ErrorAction Stop
if ($process.ProcessName -ne 'stet-v2-desktop') {
    throw "Process $ProcessId is '$($process.ProcessName)', not the Stet desktop app."
}
$process.Refresh()
$hwnd = $process.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) { throw 'The app has no main window.' }

$root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
$condition = New-Object System.Windows.Automation.PropertyCondition(
    [System.Windows.Automation.AutomationElement]::IsScrollPatternAvailableProperty, $true)
$found = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)

$chosen = $null
$pattern = $null
$candidates = @()
foreach ($element in $found) {
    try {
        $candidate = $element.GetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern)
    } catch {
        continue
    }
    $candidates += [pscustomobject]@{
        name       = $element.Current.Name
        class      = $element.Current.ClassName
        scrollable = $candidate.Current.VerticallyScrollable
        percent    = $candidate.Current.VerticalScrollPercent
    }
    if ($null -eq $chosen -and $candidate.Current.VerticallyScrollable -and $candidate.Current.VerticalScrollPercent -lt 100) {
        $chosen = $element
        $pattern = $candidate
    }
}
if ($null -eq $chosen) {
    $report = [pscustomobject]@{
        scrolled = $false
        reason   = 'no vertically scrollable element below 100 percent'
        candidates = $candidates
    }
    $report | ConvertTo-Json -Depth 5
    exit 2
}

$amount = if ($Direction -eq 'Down') {
    [System.Windows.Automation.ScrollAmount]::LargeIncrement
} else {
    [System.Windows.Automation.ScrollAmount]::LargeDecrement
}
for ($step = 0; $step -lt $Increments; $step++) {
    $pattern.Scroll([System.Windows.Automation.ScrollAmount]::NoAmount, $amount)
    Start-Sleep -Milliseconds 350
}

[pscustomobject]@{
    scrolled     = $true
    increments   = $Increments
    direction    = $Direction
    element_name = $chosen.Current.Name
    element_class = $chosen.Current.ClassName
    percent_after = $pattern.Current.VerticalScrollPercent
    candidates   = $candidates
} | ConvertTo-Json -Depth 5
