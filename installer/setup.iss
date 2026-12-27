; iscc /DVersion=0.1.0 /DExt=uhud installer\setup.iss
[Setup]
AppId={{6B1C7E52-2F0B-4C55-9B3A-7C2B8E4D9A11}
AppName=UHUD Viewer
AppVersion={#Version}
DefaultDirName={autopf}\UHUD Viewer
DefaultGroupName=UHUD Viewer
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
UninstallDisplayIcon={app}\uhud-viewer.exe
OutputDir=..\dist
OutputBaseFilename=uhud-viewer-{#Version}-setup-x64
Compression=lzma2
SolidCompression=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\uhud-viewer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\samples\room.{#Ext}"; DestDir: "{app}\samples"; Flags: ignoreversion

[Icons]
Name: "{group}\UHUD Viewer"; Filename: "{app}\uhud-viewer.exe"
Name: "{autodesktop}\UHUD Viewer"; Filename: "{app}\uhud-viewer.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.{#Ext}"; ValueType: string; ValueData: "UhudViewer.Scene"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\UhudViewer.Scene"; ValueType: string; ValueData: "UHUD scene"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\UhudViewer.Scene\DefaultIcon"; ValueType: string; ValueData: "{app}\uhud-viewer.exe,0"
Root: HKA; Subkey: "Software\Classes\UhudViewer.Scene\shell\open\command"; ValueType: string; ValueData: """{app}\uhud-viewer.exe"" ""%1"""

[Run]
Filename: "{app}\uhud-viewer.exe"; Description: "{cm:LaunchProgram,UHUD Viewer}"; Flags: nowait postinstall skipifsilent
