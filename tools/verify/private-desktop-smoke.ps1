<#
.SYNOPSIS
Tests WebView2 window and model controls on an inactive Windows desktop.
.DESCRIPTION
Never switches desktops, sends physical input, captures a selection, or accesses the clipboard.
Uses a fresh synthetic profile and dedicated shortcuts. StatusOnly needs no model or CDP.
ModelRecovery uses UI Automation, exits only its own loaded backend, and checks that Load recovers.
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Executable,
  [string]$Server,
  [string]$Model,
  [string]$PlaywrightModule,
  [int]$Port = 9403,
  [switch]$StatusOnly,
  [switch]$ModelRecovery
)
$ErrorActionPreference = 'Stop'
if ($StatusOnly -and $ModelRecovery) { throw 'Choose one private desktop smoke mode.' }
$useCdp = -not ($StatusOnly -or $ModelRecovery)
$inputs = @($Executable)
if (-not $StatusOnly) { $inputs += @($Server, $Model) }
if ($useCdp) { $inputs += $PlaywrightModule }
foreach ($path in $inputs) {
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing test input: $path" }
}
if ($useCdp -and (Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue)) {
  throw "Test port $Port is already occupied. No alternate port will be chosen."
}
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class StetSmokeDesktop {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  public struct Startup { public int cb; public string reserved, desktop, title; public int x,y,w,h,xc,yc,fill,flags; public short show,cbReserved; public IntPtr reserved2,input,output,error; }
  [StructLayout(LayoutKind.Sequential)] public struct ProcessInfo { public IntPtr process,thread; public int pid,tid; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] public static extern IntPtr CreateDesktop(string name,IntPtr device,IntPtr mode,int flags,uint access,IntPtr attrs);
  [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] public static extern bool CreateProcess(string app,string cmd,IntPtr pa,IntPtr ta,bool inherit,int flags,IntPtr env,string cwd,ref Startup startup,out ProcessInfo info);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
  public delegate bool Callback(IntPtr window,IntPtr data);
  [DllImport("user32.dll")] public static extern bool EnumDesktopWindows(IntPtr desktop,Callback callback,IntPtr data);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr window,System.Text.StringBuilder title,int count);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window,int command);
  public static IntPtr MainWindow(IntPtr desktop,uint pid) {
    IntPtr found=IntPtr.Zero;
    EnumDesktopWindows(desktop,(w,d)=>{ uint owner; GetWindowThreadProcessId(w,out owner);
      if(owner==pid) { var title=new System.Text.StringBuilder(256); GetWindowText(w,title,256);
        if(title.ToString()=="Stet V2") { found=w; return false; } }
      return true;
    },IntPtr.Zero);
    if(found==IntPtr.Zero) throw new Exception("The test process has no Stet window on its private desktop.");
    return found;
  }
}
'@
$root = Join-Path $env:LOCALAPPDATA ('Temp/stet-native-smoke-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$config = @{
  schema=1
  general=@{show_welcome=$false;startup_requested=$false}
  shortcuts=@{bindings=@(
    @{id='review';binding='Ctrl+Alt+Shift+F9';mode='panel';task='full'},
    @{id='silent';binding='Ctrl+Alt+Shift+F10';mode='silent';task='spelling'},
    @{id='rewrite';binding='Ctrl+Alt+Shift+F11';mode='panel';task='rewrite'}
  )}
}
if (-not $StatusOnly) {
  $config.backend=@{executable=@{path=(Resolve-Path -LiteralPath $Server).Path;unavailable=$false};device='auto'}
  $config.models=@{correction=@{path=(Resolve-Path -LiteralPath $Model).Path;unavailable=$false;autoload=$false;keep_loaded=$true;idle_seconds=300}}
}
$config | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath "$root/config.v2.json"
$name = 'StetSmoke' + [Guid]::NewGuid().ToString('N')
$desktop = [StetSmokeDesktop]::CreateDesktop($name,[IntPtr]::Zero,[IntPtr]::Zero,0,0x01FF,[IntPtr]::Zero)
if ($desktop -eq [IntPtr]::Zero) { throw "Private desktop creation failed: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
$variables = @('STET_VERIFY','STET_DATA_ROOT','WEBVIEW2_USER_DATA_FOLDER','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS')
$saved = @{}
foreach ($key in $variables) { $saved[$key] = [Environment]::GetEnvironmentVariable($key) }
$info = New-Object StetSmokeDesktop+ProcessInfo
try {
  $env:STET_VERIFY='1'
  $env:STET_DATA_ROOT=$root
  $env:WEBVIEW2_USER_DATA_FOLDER="$root/webview"
  if ($useCdp) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$Port" }
  else { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '' }
  $startup = New-Object StetSmokeDesktop+Startup
  $startup.cb = [Runtime.InteropServices.Marshal]::SizeOf($startup)
  $startup.desktop="winsta0\$name"
  $executablePath=(Resolve-Path -LiteralPath $Executable).Path
  if (-not [StetSmokeDesktop]::CreateProcess($executablePath,"`"$executablePath`"",[IntPtr]::Zero,[IntPtr]::Zero,$false,0,[IntPtr]::Zero,(Split-Path $executablePath),[ref]$startup,[ref]$info)) {
    throw "Private launch failed: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())"
  }
  if ($useCdp) {
    & node "$PSScriptRoot/private-desktop-smoke.mjs" $Port $PlaywrightModule
    if ($LASTEXITCODE -ne 0) { throw "WebView2 smoke failed; profile retained at $root" }
  }
  $limit = [DateTime]::UtcNow.AddSeconds(15)
  do {
    try { $main = [StetSmokeDesktop]::MainWindow($desktop,$info.pid); break }
    catch { if ([DateTime]::UtcNow -gt $limit) { throw }; Start-Sleep -Milliseconds 100 }
  } while ($true)
  Add-Type -AssemblyName UIAutomationClient

  function Wait-Smoke([string]$Label, [int]$Seconds, [scriptblock]$Probe) {
    $limit = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
      $value = & $Probe
      if ($value) { return $value }
      if ([DateTime]::UtcNow -gt $limit) { throw "Timed out waiting for $Label. Evidence: $root" }
      Start-Sleep -Milliseconds 100
    } while ($true)
  }

  function Find-SmokeButton($Property, [string]$Value) {
    $window = [Windows.Automation.AutomationElement]::FromHandle($main)
    $name = [Windows.Automation.PropertyCondition]::new($Property, $Value)
    $button = [Windows.Automation.PropertyCondition]::new(
      [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    $condition = [Windows.Automation.AndCondition]::new($name, $button)
    $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
  }

  function Close-WithButton {
    $button = Wait-Smoke 'the WebView2 close button' 15 {
      Find-SmokeButton ([Windows.Automation.AutomationElement]::AutomationIdProperty) 'app-close'
    }
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $limit = [DateTime]::UtcNow.AddSeconds(3)
    while ([StetSmokeDesktop]::IsWindowVisible($main) -and [DateTime]::UtcNow -lt $limit) {
      Start-Sleep -Milliseconds 50
    }
  }
  if ($ModelRecovery) {
    $eventsFile = Join-Path $root 'logs/events.jsonl'
    function Get-SmokeEvents {
      if (Test-Path -LiteralPath $eventsFile) {
        $stream = [System.IO.File]::Open(
          $eventsFile,
          [System.IO.FileMode]::Open,
          [System.IO.FileAccess]::Read,
          ([System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete)
        )
        try {
          $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8, $true)
          try {
            while ($null -ne ($line = $reader.ReadLine())) {
              if ([string]::IsNullOrWhiteSpace($line)) { continue }
              try { $line | ConvertFrom-Json } catch [System.ArgumentException] { }
            }
          } finally {
            $reader.Dispose()
          }
        } finally {
          $stream.Dispose()
        }
      }
    }
    function Get-OwnBackend {
      Get-CimInstance Win32_Process -Filter "ParentProcessId=$($info.pid)" |
        Where-Object { $_.ExecutablePath -eq $config.backend.executable.path } |
        Select-Object -First 1
    }
    $settings = Wait-Smoke 'Settings' 15 {
      Find-SmokeButton ([Windows.Automation.AutomationElement]::AutomationIdProperty) 'app-settings'
    }
    $settings.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $models = Wait-Smoke 'Models' 15 {
      Find-SmokeButton ([Windows.Automation.AutomationElement]::NameProperty) 'Models'
    }
    $models.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    function Get-LoadButton {
      Find-SmokeButton ([Windows.Automation.AutomationElement]::NameProperty) 'Load model'
    }
    $load = Wait-Smoke 'an enabled Load model button' 15 {
      $button = Get-LoadButton
      if ($button -and $button.Current.IsEnabled) { $button }
    }
    $load.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Wait-Smoke 'the first Ready event' 150 { Get-SmokeEvents | Where-Object event -eq 'model_ready' | Select-Object -First 1 } | Out-Null
    Wait-Smoke 'Load to be disabled while Ready' 10 { $button = Get-LoadButton; $button -and -not $button.Current.IsEnabled } | Out-Null
    $oldBackend = Wait-Smoke 'the test desktop backend' 10 { Get-OwnBackend }
    $oldProcess = Get-Process -Id $oldBackend.ProcessId
    $startDifference = ($oldProcess.StartTime.ToUniversalTime() - $oldBackend.CreationDate.ToUniversalTime()).TotalMilliseconds
    if ($oldProcess.Path -ne $config.backend.executable.path -or [Math]::Abs($startDifference) -ge 1) {
      throw "The backend identity changed before the test could stop it. Evidence: $root"
    }
    $nvidia = Get-Command nvidia-smi.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($nvidia) {
      $computePids = & $nvidia.Path --query-compute-apps=pid --format=csv,noheader,nounits
      if ($LASTEXITCODE -eq 0 -and $computePids -contains [string]$oldProcess.Id) {
        "Initial backend is registered as an NVIDIA compute process ($($oldProcess.Id))."
      }
    }
    Stop-Process -InputObject $oldProcess
    Wait-Smoke 'the owned server exit' 15 {
      Get-SmokeEvents | Where-Object { $_.event -eq 'backend_failed' -and $_.reason -eq 'server_exited' } | Select-Object -First 1
    } | Out-Null
    $reload = Wait-Smoke 'Load model after a server exit' 15 {
      $button = Get-LoadButton
      if ($button -and $button.Current.IsEnabled) { $button }
    }
    $reload.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Wait-Smoke 'the recovered Ready event' 150 { @(Get-SmokeEvents | Where-Object event -eq 'model_ready').Count -eq 2 } | Out-Null
    $newBackend = Wait-Smoke 'a fresh backend process' 10 { Get-OwnBackend | Where-Object ProcessId -ne $oldBackend.ProcessId }
    Wait-Smoke 'Load to be disabled after recovery' 10 { $button = Get-LoadButton; $button -and -not $button.Current.IsEnabled } | Out-Null
    "PASS: Load was disabled while Ready, enabled after the owned exit, and loaded a new backend ($($oldBackend.ProcessId) to $($newBackend.ProcessId)); evidence: $root"
  }
  if (-not $useCdp) { Close-WithButton }
  if ([StetSmokeDesktop]::IsWindowVisible($main)) {
    throw "REGRESSION: first close left the window visible. Evidence: $root"
  }
  # Replay the Win32 reveal used after a capture refusal, without touching the clipboard.
  [StetSmokeDesktop]::ShowWindow($main,4) | Out-Null
  if (-not [StetSmokeDesktop]::IsWindowVisible($main)) { throw 'Status window was not shown.' }
  Close-WithButton
  if ([StetSmokeDesktop]::IsWindowVisible($main)) {
    throw "REGRESSION: X left the Win32 status window visible. Evidence: $root"
  }
  "PASS: X hid the native window after a nonactivating status reveal; evidence: $root"
} finally {
  if ($info.pid -ne 0) { Stop-Process -Id $info.pid -ErrorAction SilentlyContinue }
  if ($info.thread -ne [IntPtr]::Zero) { [StetSmokeDesktop]::CloseHandle($info.thread) | Out-Null }
  if ($info.process -ne [IntPtr]::Zero) { [StetSmokeDesktop]::CloseHandle($info.process) | Out-Null }
  [StetSmokeDesktop]::CloseDesktop($desktop) | Out-Null
  foreach ($key in $variables) { [Environment]::SetEnvironmentVariable($key,$saved[$key]) }
}
