# uia-invoke.ps1 - activate one element inside the launched app window via UI Automation.
#
# Run under WINDOWS POWERSHELL 5.1:
#   powershell.exe -NoProfile -File tools/verify/uia-invoke.ps1 -ProcessId <pid> -NameContains "synthetic"
#
# This is the approved interaction fallback: Invoke/Select on an element INSIDE
# the window this harness launched. No SendInput, no synthetic keystrokes, no
# other application's window. Output is JSON naming exactly what was activated so
# an image produced after it can be labelled automation-assisted.

param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][string]$NameContains,
    [int]$TimeoutMs = 8000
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

$deadline = (Get-Date).AddMilliseconds($TimeoutMs)
do {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    $candidates = @()
    foreach ($element in $all) {
        try { $name = $element.Current.Name } catch { continue }
        if ([string]::IsNullOrEmpty($name)) { continue }
        if ($name.IndexOf($NameContains, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            $candidates += $element
        }
    }
    if ($candidates.Count -gt 0) { break }
    Start-Sleep -Milliseconds 400
} while ((Get-Date) -lt $deadline)

if ($candidates.Count -eq 0) {
    [pscustomobject]@{ invoked = $false; reason = 'no element name contained the text'; name_contains = $NameContains } | ConvertTo-Json
    exit 2
}

foreach ($element in $candidates) {
    $current = $element.Current
    try {
        $invoke = $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        $invoke.Invoke()
        [pscustomobject]@{ invoked = $true; pattern = 'Invoke'; name = $current.Name; control_type = $current.ControlType.ProgrammaticName } | ConvertTo-Json
        exit 0
    } catch {}
    try {
        $select = $element.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
        $select.Select()
        [pscustomobject]@{ invoked = $true; pattern = 'SelectionItem'; name = $current.Name; control_type = $current.ControlType.ProgrammaticName } | ConvertTo-Json
        exit 0
    } catch {}
}

$names = @($candidates | ForEach-Object { $_.Current.Name })
[pscustomobject]@{ invoked = $false; reason = 'matched elements expose no Invoke/SelectionItem pattern'; matches = $names } | ConvertTo-Json -Depth 4
exit 3
