# uia-scrollable.ps1 - report whether the launched app exposes a scrollable pane.
#
# Run under WINDOWS POWERSHELL 5.1:
#   powershell.exe -NoProfile -File tools/verify/uia-scrollable.ps1 -ProcessId <pid>
#
# Read-only probe: enumerates elements inside the launched window and reports the
# ones that expose a vertical ScrollPattern. It scrolls nothing and sends no
# input. Output JSON {scrollable: bool, candidates: [...]}; exit 0 when a
# scrollable pane exists, 2 when none does (honest "not evidenced" answer).

param([Parameter(Mandatory)][int]$ProcessId)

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
$candidates = @()
foreach ($element in $found) {
    try { $pattern = $element.GetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern) } catch { continue }
    $candidates += [pscustomobject]@{
        name       = $element.Current.Name
        class      = $element.Current.ClassName
        scrollable = $pattern.Current.VerticallyScrollable
        percent    = $pattern.Current.VerticalScrollPercent
    }
}
$scrollable = @($candidates | Where-Object { $_.scrollable })
$report = [pscustomobject]@{
    scrollable = ($scrollable.Count -gt 0)
    candidates = $candidates
    note       = 'read-only probe; nothing was scrolled and no input was sent'
}
$report | ConvertTo-Json -Depth 5
if ($scrollable.Count -eq 0) { exit 2 }
exit 0
