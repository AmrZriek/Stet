; Stet V2 - per-user installer script (UNSIGNED build).
;
; Install layout this script produces:
;   %LOCALAPPDATA%\Programs\StetV2\
;     current                                   "stet-update-pointer 1" + version line
;     versions\<version>\stet-v2-desktop.exe     host (Tauri 2 shell)
;     versions\<version>\stet-v2-uia.exe         UIA helper, required beside the host
;     versions\<version>\stet-v2-clipboard.exe   clipboard helper
;     versions\<version>\stet-v2-update.exe      updater CLI used by the owner checklist
;     versions\<version>\stet-update-manifest.txt payload manifest written at packaging time
;     staging\                                  updater staging area for a staged update
;
; Rules this script deliberately keeps:
;   * Per-user install. No elevation, no machine-wide files, no services. Install and
;     upgrade never create, enable or read a startup entry (startup and cutover stay
;     separate owner authorizations). Uninstall reconciles only the exact V2 Run value
;     that still points at the version being removed; see CurUninstallStepChanged.
;   * The version directory is never reused. A newer installer writes a NEW
;     versions\<version> folder and only then replaces "current"; an older version
;     directory is left in place so rollback keeps working.
;   * Profile and model data under %LOCALAPPDATA%\Stet\V2 is NEVER written, moved or
;     removed here, and the uninstaller leaves it untouched. This script has no
;     [UninstallDelete] section for that reason; the only file the uninstaller may
;     remove is "current", and only when it names the version being removed.
;   * This build is UNSIGNED. Authenticode signing, the signing identity, timestamp
;     authority and artifact digests are owner steps documented in
;     tools/packaging/README.md. Never label the produced setup "signed".

#define AppName "Stet"
#define AppPublisher "Stet"
#define PointerHeader "stet-update-pointer 1"

#ifndef AppVersion
  #error AppVersion is required: build-installer.ps1 passes /DAppVersion=<version>
#endif

#ifndef VersionInfoVersion
  #define VersionInfoVersion AppVersion
#endif

#ifndef StageDir
  #error StageDir is required: build-installer.ps1 passes /DStageDir=<payload folder>
#endif

[Setup]
; {GUID} identity: stable across versions so an upgrade replaces the same uninstall entry.
AppId={{5F2E7B1C-9C6A-4F4E-9A3B-2C1D0E8F7A61}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
VersionInfoVersion={#VersionInfoVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription=Stet per-user installer
DefaultDirName={localappdata}\Programs\StetV2
DisableWelcomePage=no
DisableDirPage=no
DisableProgramGroupPage=no
DisableReadyPage=no
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=.
OutputBaseFilename=stet-v2-{#AppVersion}-x64-unsigned
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\..\crates\stet-desktop\icons\stet.ico
WizardImageFile=assets\wizard-large.bmp
WizardSmallImageFile=assets\wizard-small.bmp
LicenseFile=..\..\LICENSE
SetupLogging=yes
UninstallDisplayName={#AppName} {#AppVersion}
UninstallDisplayIcon={app}\versions\{#AppVersion}\stet-v2-desktop.exe
; No SignTool line and no signature material: this setup is unsigned by design.

[Files]
; The whole staged payload becomes one version directory. Every installed file is
; tracked by Inno's uninstall log, so uninstall removes exactly what it installed.
Source: "{#StageDir}\*"; DestDir: "{app}\versions\{#AppVersion}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Dirs]
; The updater expects these two siblings of "current" to exist.
Name: "{app}\versions"
Name: "{app}\staging"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Icons]
Name: "{autoprograms}\{#AppName}.lnk"; Filename: "{app}\versions\{#AppVersion}\stet-v2-update.exe"; Parameters: "launch ""{app}"""; WorkingDir: "{app}"; IconFilename: "{app}\versions\{#AppVersion}\stet-v2-desktop.exe"; Flags: runminimized
Name: "{autodesktop}\{#AppName}.lnk"; Filename: "{app}\versions\{#AppVersion}\stet-v2-update.exe"; Parameters: "launch ""{app}"""; WorkingDir: "{app}"; IconFilename: "{app}\versions\{#AppVersion}\stet-v2-desktop.exe"; Flags: runminimized; Tasks: desktopicon

[Run]
Filename: "{app}\versions\{#AppVersion}\stet-v2-update.exe"; Parameters: "launch ""{app}"""; Description: "Start {#AppName}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent unchecked runminimized

[Code]
const
  StartupRunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  StartupValueName = 'StetV2';

function MoveFileEx(ExistingFile, NewFile: String; Flags: DWORD): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';

function ReadPointerVersion(var VersionText: String): Boolean;
var
  Lines: TArrayOfString;
  Index: Integer;
  ParsedVersion: Int64;
begin
  Result := False;
  if not LoadStringsFromFile(ExpandConstant('{app}\current'), Lines) then
    Exit;
  if GetArrayLength(Lines) < 2 then
    Exit;
  if (Lines[0] <> '{#PointerHeader}') or (Copy(Lines[1], 1, 8) <> 'version ') then
    Exit;
  for Index := 2 to GetArrayLength(Lines) - 1 do
    if Trim(Lines[Index]) <> '' then
      Exit;
  VersionText := Trim(Copy(Lines[1], 9, Length(Lines[1])));
  Result := (VersionText <> '') and StrToVersion(VersionText, ParsedVersion);
end;

function InstallRefusal(): String;
var
  VersionText: String;
  CurrentVersion, CandidateVersion: Int64;
begin
  Result := '';
  if DirExists(ExpandConstant('{app}\versions\{#AppVersion}')) or
     FileExists(ExpandConstant('{app}\versions\{#AppVersion}')) then
  begin
    Result := 'This version directory already exists. Stet keeps it unchanged; use the updater or choose a newer installer.';
    Exit;
  end;
  if FileExists(ExpandConstant('{app}\current')) then
  begin
    if not ReadPointerVersion(VersionText) then
    begin
      Result := 'The installed current-version pointer is unreadable. Recover it before installing.';
      Exit;
    end;
    if not StrToVersion(VersionText, CurrentVersion) or
       not StrToVersion('{#AppVersion}', CandidateVersion) then
    begin
      Result := 'The installed version cannot be compared safely. Use the updater recovery tools.';
      Exit;
    end;
    if ComparePackedVersion(CandidateVersion, CurrentVersion) <= 0 then
      Result := 'This installer is not newer than the installed version. Use explicit rollback to return to a previous version.';
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := InstallRefusal();
end;

// Write the current-version pointer in exactly the format stet-update reads:
//   stet-update-pointer 1
//   version <version>
// The pointer moves only after every file of this version is in place, which is the
// same stage-then-switch order the updater uses.
procedure WriteCurrentPointer();
var
  PointerPath: String;
  TemporaryPath: String;
  Contents: String;
begin
  PointerPath := ExpandConstant('{app}\current');
  TemporaryPath := ExpandConstant('{app}\current.new');
  Contents := '{#PointerHeader}' + #13#10 + 'version {#AppVersion}' + #13#10;
  if not SaveStringToFile(TemporaryPath, Contents, False) then
    RaiseException(Format('Stet could not write the current-version pointer at %s. The files for version {#AppVersion} are installed, but Stet will not start from them until this file exists.', [PointerPath]));
  // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH. A failed publication
  // leaves the previous pointer intact and the new version available for recovery.
  if not MoveFileEx(TemporaryPath, PointerPath, 9) then
    RaiseException('Stet could not publish the new version pointer. The previous current version is unchanged.');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Refusal: String;
begin
  if CurStep = ssInstall then
  begin
    Refusal := InstallRefusal();
    if Refusal <> '' then
      RaiseException(Refusal);
  end;
  if CurStep = ssPostInstall then
    WriteCurrentPointer();
end;

// Quote one argument exactly as the product's startup module does: wrap in quotes and
// double a trailing run of backslashes so the closing quote is not escaped. Embedded
// quotes cannot occur in these validated paths.
function QuoteArgument(Value: String): String;
var
  Trailing, Index: Integer;
begin
  Trailing := 0;
  Index := Length(Value);
  while (Index > 0) and (Value[Index] = '\') do
  begin
    Inc(Trailing);
    Dec(Index);
  end;
  Result := '"' + Value;
  for Index := 1 to Trailing do
    Result := Result + '\';
  Result := Result + '"';
end;

// The exact Run value the product writes for one installed version:
//   "<root>\versions\<version>\stet-v2-update.exe" launch "<root>" --start-in-tray
function InstalledStartupCommand(Version: String): String;
var
  Root: String;
begin
  Root := ExpandConstant('{app}');
  Result := QuoteArgument(ExpandConstant('{app}\versions\') + Version + '\stet-v2-update.exe') +
    ' launch ' + QuoteArgument(Root) + ' --start-in-tray';
end;

// Uninstall only. Never runs during install or upgrade. Reads the single exact V2 value;
// never enumerates Run or touches V1's "Stet" value.
//
// The value is changed only when it is still exactly the command for the version being
// uninstalled. If "current" then names a different version that is still installed with
// both host and updater present, the owned value is retargeted to that version's updater
// (the user's enabled choice stays enabled). Otherwise the owned value is removed.
//
// The Run value is re-read immediately before the mutation, so a concurrent change made
// before that read is preserved. Registry writes/deletes are not compare-and-swap: a
// writer between the final read and the mutation can still be overwritten or lost.
procedure ReconcileStartupEntry();
var
  RunValue, NextVersion, Replacement: String;
  Retarget: Boolean;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName, RunValue) then
  begin
    Log('Stet V2 startup cleanup: the StetV2 Run value is absent, not a string, or unreadable; left unchanged.');
    Exit;
  end;
  if RunValue <> InstalledStartupCommand('{#AppVersion}') then
  begin
    Log('Stet V2 startup cleanup: the StetV2 Run value is not the exact command for version {#AppVersion}; left unchanged.');
    Exit;
  end;

  Retarget := False;
  NextVersion := '';
  if ReadPointerVersion(NextVersion) and
     (NextVersion <> '{#AppVersion}') and
     FileExists(ExpandConstant('{app}\versions\') + NextVersion + '\stet-v2-desktop.exe') and
     FileExists(ExpandConstant('{app}\versions\') + NextVersion + '\stet-v2-update.exe') then
  begin
    Retarget := True;
    Replacement := InstalledStartupCommand(NextVersion);
  end;

  // Re-read immediately before mutation. Re-check the exact owned value, not just the
  // value name, so a foreign or retargeted value is never replaced or deleted.
  if not RegQueryStringValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName, RunValue) then
  begin
    Log('Stet V2 startup cleanup: the StetV2 Run value changed or became unreadable before the update; left unchanged.');
    Exit;
  end;
  if RunValue <> InstalledStartupCommand('{#AppVersion}') then
  begin
    Log('Stet V2 startup cleanup: the StetV2 Run value changed before the update; the concurrent value was preserved.');
    Exit;
  end;

  if Retarget then
  begin
    if RegWriteStringValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName, Replacement) then
    begin
      if RegQueryStringValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName, RunValue) and
         (RunValue = Replacement) then
        Log('Stet V2 startup cleanup: retargeted the StetV2 Run value to version ' + NextVersion + '.')
      else
        Log('Stet V2 startup cleanup: writing the retargeted StetV2 Run value reported success, but the value did not read back as written.');
    end
    else
      Log('Stet V2 startup cleanup: writing the retargeted StetV2 Run value failed; the retarget is not confirmed.');
  end
  else
  begin
    if RegDeleteValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName) then
    begin
      if RegQueryStringValue(HKEY_CURRENT_USER, StartupRunKey, StartupValueName, RunValue) then
        Log('Stet V2 startup cleanup: deleting the StetV2 Run value reported success, but the value is still readable as a string.')
      else
        Log('Stet V2 startup cleanup: deleting the StetV2 Run value for version {#AppVersion} reported success; it is no longer readable as a string.');
    end
    else
      Log('Stet V2 startup cleanup: deleting the StetV2 Run value failed; removal is not confirmed.');
  end;
end;

// Uninstall must not strand a pointer at a version whose files are being removed, and
// must not point a newer installed version at nothing. Remove "current" only when it
// names the version this uninstaller belongs to; never touch profiles or models.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  PointerPath: String;
  VersionText: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    PointerPath := ExpandConstant('{app}\current');
    if FileExists(PointerPath) and ReadPointerVersion(VersionText) then
      if (VersionText = '{#AppVersion}') or
         not FileExists(ExpandConstant('{app}\versions\') + VersionText + '\stet-v2-desktop.exe') then
        DeleteFile(PointerPath);
    // Pointer cleanup has already run, so a remaining pointer names an installed host.
    ReconcileStartupEntry();
  end;
end;
