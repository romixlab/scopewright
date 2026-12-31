; The Windows installer of Scopewright (PLAT-52), built with Inno Setup 7 by release.yml:
;
;   iscc /DAppVersion=0.27.0 /DPayload=C:\path\to\pkg /O<out> deploy\scopewright.iss
;
; Payload is the unpacked release folder of the Windows package: scopewright.exe, scopewright-launch.exe,
; sw_worker.exe and the rest. Per user, no administrator: everything goes to %LOCALAPPDATA%\Programs\Scopewright and HKCU.
;
;   Scopewright.exe       the launcher (scopewright-launch.exe); the Start menu entry and PATH point here
;   scopewright.ico
;   releases\<ID>\        one folder per release, written by `scopewright self install`, never by this script
;   state.toml            which release a start runs
;
; The installer copies the launcher and the icon, then runs the payload's `scopewright self install --root {app}`,
; which keeps the payload as a release folder, makes it current and marks it good. An update after that is the
; app's own (it adds a release folder); the installer is not run again. The uninstaller removes the whole folder,
; the entries and the PATH entry. The person's projects in %USERPROFILE%\Scopewright are never touched.

#ifndef AppVersion
  #error Pass the version: /DAppVersion=X.Y.Z
#endif
#ifndef Payload
  #error Pass the unpacked release folder: /DPayload=DIR
#endif

; The window and both entries carry it, so the taskbar groups and pins the window under the entry: the Rust side is
; APP_USER_MODEL_ID in crates/product/scopewright/src/lib.rs, held equal by a test there
#define AppUserModelId "VHRD.Scopewright"

[Setup]
; Fixed for good: Windows knows an install, and the update over it, by this id
AppId={{9F94A3B9-6211-4A50-8860-799A2AF0575F}
AppName=Scopewright
AppVersion={#AppVersion}
AppVerName=Scopewright {#AppVersion}
AppPublisher=VHRD
AppPublisherURL=https://github.com/romixlab/scopewright
AppSupportURL=https://github.com/romixlab/scopewright/issues
AppComments=Protocol analyzer and device bench
PrivilegesRequired=lowest
DefaultDirName={userpf}\Scopewright
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=Scopewright-{#AppVersion}-setup
SetupIconFile=scopewright.ico
UninstallDisplayIcon={app}\scopewright.ico
UninstallDisplayName=Scopewright
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; the PATH task changes the user's environment: tell running programs
ChangesEnvironment=yes
; the scopewright: addresses below: tell the desktop
ChangesAssociations=yes
; a running Scopewright is asked to close before its launcher is replaced
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Put an icon on the desktop"; Flags: unchecked
Name: "addtopath"; Description: "Add Scopewright to PATH, so ""scopewright"" runs in a terminal"

[Files]
Source: "{#Payload}\scopewright-launch.exe"; DestDir: "{app}"; DestName: "Scopewright.exe"; Flags: ignoreversion
Source: "scopewright.ico"; DestDir: "{app}"; Flags: ignoreversion
; unpacked to the setup's temporary folder, which is removed when setup ends; `self install` copies it to releases\
Source: "{#Payload}\*"; DestDir: "{tmp}\payload"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Scopewright"; Filename: "{app}\Scopewright.exe"; IconFilename: "{app}\scopewright.ico"; \
  AppUserModelID: "{#AppUserModelId}"; Comment: "Protocol analyzer and device bench"
Name: "{autodesktop}\Scopewright"; Filename: "{app}\Scopewright.exe"; IconFilename: "{app}\scopewright.ico"; \
  AppUserModelID: "{#AppUserModelId}"; Comment: "Protocol analyzer and device bench"; Tasks: desktopicon

[Registry]
; scopewright: addresses, the links to a place in a recording (PLAT-86). The link is one quoted argument, and the app refuses a
; link that anything stands beside
Root: HKCU; Subkey: "Software\Classes\scopewright"; ValueType: string; ValueData: "URL:Scopewright link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\scopewright"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\scopewright\DefaultIcon"; ValueType: string; ValueData: "{app}\scopewright.ico"
Root: HKCU; Subkey: "Software\Classes\scopewright\shell\open\command"; ValueType: string; \
  ValueData: """{app}\Scopewright.exe"" ""%1"""

[Run]
Filename: "{app}\Scopewright.exe"; Description: "Start Scopewright"; Flags: postinstall nowait skipifsilent

[UninstallDelete]
; what `scopewright self` and the updater wrote; the launcher, the icon and the uninstaller are removed as installed
Type: filesandordirs; Name: "{app}\releases"
Type: filesandordirs; Name: "{app}\downloads"
Type: files; Name: "{app}\state.toml"
Type: files; Name: "{app}\state.lock"
Type: files; Name: "{app}\skill.toml"
Type: files; Name: "{app}\skill.lock"
; half-written files, and launchers an update replaced while they ran (Scopewright.exe.oldN.tmp)
Type: files; Name: "{app}\*.tmp"
Type: dirifempty; Name: "{app}"

[Code]
const
  EnvironmentKey = 'Environment';

var
  SelfInstallFailed: Boolean;

{ True when the ;-separated Path holds Dir, case ignored }
function PathHolds(Path, Dir: String): Boolean;
begin
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Path) + ';') > 0;
end;

procedure AddToPath(Dir: String);
var
  Path: String;
begin
  if not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Path) then
    Path := '';
  if PathHolds(Path, Dir) then
    Exit;
  if (Path <> '') and (Copy(Path, Length(Path), 1) <> ';') then
    Path := Path + ';';
  RegWriteExpandStringValue(HKCU, EnvironmentKey, 'Path', Path + Dir);
end;

procedure RemoveFromPath(Dir: String);
var
  Path: String;
  At: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Path) then
    Exit;
  Path := ';' + Path + ';';
  At := Pos(';' + Uppercase(Dir) + ';', Uppercase(Path));
  if At = 0 then
    Exit;
  Delete(Path, At, Length(Dir) + 1);
  Path := Copy(Path, 2, Length(Path) - 2);
  if Path = '' then
    RegDeleteValue(HKCU, EnvironmentKey, 'Path')
  else
    RegWriteExpandStringValue(HKCU, EnvironmentKey, 'Path', Path);
end;

procedure LogLines(Lines: TArrayOfString);
var
  I: Integer;
begin
  for I := 0 to GetArrayLength(Lines) - 1 do
    Log(Lines[I]);
end;

{ The payload keeps itself as a release folder of the install and becomes the current, good release }
procedure SelfInstall;
var
  Output: TExecOutput;
  ResultCode: Integer;
  Ran: Boolean;
begin
  Ran := ExecAndCaptureOutput(ExpandConstant('{tmp}\payload\scopewright.exe'),
    'self install --root ' + AddQuotes(ExpandConstant('{app}')), ExpandConstant('{tmp}\payload'), SW_HIDE,
    ewWaitUntilTerminated, ResultCode, Output);
  LogLines(Output.StdOut);
  LogLines(Output.StdErr);
  if Ran and (ResultCode = 0) then
    Exit;
  SelfInstallFailed := True;
  Log(Format('scopewright self install failed: started %d, exit code %d', [Ord(Ran), ResultCode]));
  SuppressibleMsgBox('Scopewright could not set up its release folder, so it will not start. The setup log says why.',
    mbCriticalError, MB_OK, IDOK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('addtopath') then
      AddToPath(ExpandConstant('{app}'));
    SelfInstall;
  end;
end;

{ A failed self install fails a silent install too }
function GetCustomSetupExitCode: Integer;
begin
  if SelfInstallFailed then
    Result := 1
  else
    Result := 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
