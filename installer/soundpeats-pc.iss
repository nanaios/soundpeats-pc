; Installer for soundpeats-pc (Inno Setup 6). Built by scripts/release.ps1, which passes the
; version:  ISCC /DAppVersion=0.2.0 installer\soundpeats-pc.iss
;
; Installs for the current user only (no administrator rights) into
; %LOCALAPPDATA%\Programs\soundpeats-pc. Running a newer installer over an installed copy
; updates it in place; the app's own updater does that with /SILENT.

#ifndef AppVersion
  #error Pass the version: ISCC /DAppVersion=x.y.z installer\soundpeats-pc.iss
#endif

[Setup]
; Identifies the installed app across versions. Never change it.
AppId={{1F638943-5297-4263-B542-275115E8AA43}
AppName=soundpeats-pc
AppVersion={#AppVersion}
AppVerName=soundpeats-pc {#AppVersion}
AppPublisher=nanaios
AppPublisherURL=https://github.com/nanaios/soundpeats-pc
AppSupportURL=https://github.com/nanaios/soundpeats-pc/issues
AppUpdatesURL=https://github.com/nanaios/soundpeats-pc/releases
AppComments=Unofficial app for the SOUNDPEATS Air6 Pro earbuds
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={autopf}\soundpeats-pc
DisableProgramGroupPage=yes
OutputDir=..\target\installer
OutputBaseFilename=soundpeats-pc-setup-{#AppVersion}
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\soundpeats-pc.exe
UninstallDisplayName=soundpeats-pc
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
Name: "desktopicon"; Description: "デスクトップにショートカットを作る"; Flags: unchecked

[Files]
Source: "..\target\release\soundpeats-pc.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\target\release\THIRD_PARTY_LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\soundpeats-pc"; Filename: "{app}\soundpeats-pc.exe"; Comment: "SOUNDPEATS Air6 Pro を操作する（非公式）"
Name: "{autodesktop}\soundpeats-pc"; Filename: "{app}\soundpeats-pc.exe"; Tasks: desktopicon

[Run]
; Not marked skipifsilent: after an update (/SILENT) the app starts again by itself.
Filename: "{app}\soundpeats-pc.exe"; Description: "soundpeats-pc を起動する"; Flags: nowait postinstall
