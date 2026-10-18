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
;   * Per-user install. No elevation, no machine-wide files, no services, no startup
;     registration (startup and cutover stay separate owner authorizations).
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

#define AppName "Stet V2"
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
VersionInfoDescription=Stet V2 per-user installer
DefaultDirName={localappdata}\Programs\StetV2
DisableDirPage=yes
DisableProgramGroupPage=yes
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=.
OutputBaseFilename=stet-v2-{#AppVersion}-x64-unsigned
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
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

[Icons]
Name: "{autoprograms}\{#AppName}.lnk"; Filename: "{app}\versions\{#AppVersion}\stet-v2-update.exe"; Parameters: "launch ""{app}"""; WorkingDir: "{app}"; IconFilename: "{app}\versions\{#AppVersion}\stet-v2-desktop.exe"; Flags: runminimized

[Run]
Filename: "{app}\versions\{#AppVersion}\stet-v2-update.exe"; Parameters: "launch ""{app}"""; Description: "Start {#AppName}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent unchecked runminimized

[Code]
function MoveFileEx(ExistingFile, NewFile: String; Flags: DWORD): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';

function ReadPointerVersion(var VersionText: String): Boolean;
var
  Lines: TArrayOfString;
  Index: Integer;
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
  Result := VersionText <> '';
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
  end;
end;
