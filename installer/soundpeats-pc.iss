; Installer for the app (Inno Setup 6). Built by scripts/release.ps1, which passes the
; version:  ISCC /DAppVersion=0.2.0 installer\soundpeats-pc.iss
;
; Installs for the current user only (no administrator rights) into
; %LOCALAPPDATA%\Programs\soundpeats-pc. Running a newer installer over an installed copy
; updates it in place; the app's own updater does that with /SILENT.

#ifndef AppVersion
  #error Pass the version: ISCC /DAppVersion=x.y.z installer\soundpeats-pc.iss
#endif
; The name shown to the user: `display-name` in Cargo.toml, which build.rs puts into the exe.
#define AppExe "soundpeats-pc.exe"
#define AppName GetStringFileInfo(AddBackslash(SourcePath) + "..\target\release\" + AppExe, "ProductName")
#if AppName == ""
  #error Build the exe first: cargo build --release
#endif

[Setup]
; Identifies the installed app across versions. Never change it.
AppId={{1F638943-5297-4263-B542-275115E8AA43}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=nanaios
AppPublisherURL=https://github.com/nanaios/soundpeats-pc
AppSupportURL=https://github.com/nanaios/soundpeats-pc/issues
AppUpdatesURL=https://github.com/nanaios/soundpeats-pc/releases
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={autopf}\soundpeats-pc
DisableProgramGroupPage=yes
OutputDir=..\target\installer
OutputBaseFilename=soundpeats-pc-setup-{#AppVersion}
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Close a running copy before replacing its files; the [Run] entry starts it again.
CloseApplications=yes
RestartApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\target\release\THIRD_PARTY_LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Shortcuts of 0.1.0, which had another name.
Type: files; Name: "{autoprograms}\soundpeats-pc.lnk"
Type: files; Name: "{autodesktop}\soundpeats-pc.lnk"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; Not marked skipifsilent: after an update (/SILENT) the app starts again by itself.
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall

[UninstallDelete]
; The app's own settings (src/gui/prefs.rs). The earbuds keep theirs.
Type: filesandordirs; Name: "{userappdata}\soundpeats-pc"

[Code]
// Runs the app with an option and waits until it is done.
procedure RunApp(ExePath, Option: String);
var
  ResultCode: Integer;
begin
  Exec(ExePath, Option, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

// Before an update, ends the running app: it stays in the tray when its window is closed, so
// CloseApplications alone may not end it. The exe about to be installed is used, as an older
// one may not know "--quit" (0.3.0 and earlier do not stay in the tray, and CloseApplications
// ends them).
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if WizardForm.PrevAppDir = '' then
    Exit;
  ExtractTemporaryFile('{#AppExe}');
  RunApp(ExpandConstant('{tmp}\{#AppExe}'), '--quit');
end;

// Before an uninstall, ends the app running in the tray, so its exe can be removed.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and FileExists(ExpandConstant('{app}\{#AppExe}')) then
    RunApp(ExpandConstant('{app}\{#AppExe}'), '--quit');
end;
