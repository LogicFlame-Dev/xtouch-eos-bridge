; Windows installer for Eos Bridge (Inno Setup 6 or 7).
; Built by the GitHub workflow:  ISCC /DAppVersion=2.32.0 installer\windows\eos-bridge.iss
; Output: dist\EosBridge-Setup-<version>.exe

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6F0E7C1A-8E3B-4D5C-9A47-E05B71D6C2F4}
AppName=Eos Bridge
AppVersion={#AppVersion}
AppVerName=Eos Bridge {#AppVersion}
AppPublisher=LogicFlame Development
AppPublisherURL=https://logicflame.dev
AppSupportURL=https://github.com/LogicFlame-Dev/eos-bridge
DefaultDirName={autopf}\Eos Bridge
DefaultGroupName=Eos Bridge
DisableProgramGroupPage=yes
; Installs for the current user without asking for admin; the first page
; offers "all users" too.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\eos-bridge.exe
UninstallDisplayName=Eos Bridge
OutputDir=..\..\dist
OutputBaseFilename=EosBridge-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Close a running copy before replacing it.
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\eos-bridge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Eos Bridge"; Filename: "{app}\eos-bridge.exe"
Name: "{autodesktop}\Eos Bridge"; Filename: "{app}\eos-bridge.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\eos-bridge.exe"; Description: "{cm:LaunchProgram,Eos Bridge}"; Flags: nowait postinstall skipifsilent
