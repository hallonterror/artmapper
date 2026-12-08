; The Windows installer, built with Inno Setup 6 by the GitHub workflow:
;   iscc /DAppVersion=0.1.0 packaging\windows\artmapper.iss
; after `cargo build --release`. It installs for the current user only (no
; administrator rights needed), adds a Start menu entry and makes .artmap
; files open in ArtMapper.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
; Keep this id: Windows uses it to recognise updates of the same app.
AppId={{842B66A6-B6BA-4D92-8448-4FADD8918759}
AppName=ArtMapper
AppVersion={#AppVersion}
AppPublisher=ArtMapper
AppPublisherURL=https://github.com/hallonterror/artmapper
DefaultDirName={autopf}\ArtMapper
DefaultGroupName=ArtMapper
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
SetupIconFile=artmapper.ico
UninstallDisplayIcon={app}\ArtMapper.exe
OutputDir=..\..\dist
OutputBaseFilename=ArtMapper-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\artmapper.exe"; DestDir: "{app}"; DestName: "ArtMapper.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\ArtMapper"; Filename: "{app}\ArtMapper.exe"
Name: "{autodesktop}\ArtMapper"; Filename: "{app}\ArtMapper.exe"; Tasks: desktopicon

[Registry]
; .artmap project files open in ArtMapper. HKA is the current user's
; registry for a per-user install.
Root: HKA; Subkey: "Software\Classes\.artmap"; ValueType: string; ValueName: ""; ValueData: "ArtMapper.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.artmap\OpenWithProgids"; ValueType: string; ValueName: "ArtMapper.Project"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\ArtMapper.Project"; ValueType: string; ValueName: ""; ValueData: "ArtMapper project"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ArtMapper.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\ArtMapper.exe,0"
Root: HKA; Subkey: "Software\Classes\ArtMapper.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ArtMapper.exe"" ""%1"""

[Run]
Filename: "{app}\ArtMapper.exe"; Description: "{cm:LaunchProgram,ArtMapper}"; Flags: nowait postinstall skipifsilent
