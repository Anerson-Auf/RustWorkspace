#ifndef Version
  #error Version required
#endif
#ifndef Binary
  #error Binary required
#endif
[Setup]
AppId={{126F1E96-7206-4CAF-9BB0-AADD7F11F7C0}
AppName=RustWorkspace
UninstallDisplayName=RustWorkspace
AppVersion={#Version}
AppPublisher=Anerson-Auf
AppPublisherURL=https://github.com/Anerson-Auf/RustWorkspace
AppUpdatesURL=https://github.com/Anerson-Auf/RustWorkspace/releases
VersionInfoVersion={#Version}.0
DefaultDirName={localappdata}\Programs\RustWorkspace
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
AllowNoIcons=yes
WizardStyle=modern
Compression=zip/3
OutputDir=..\dist
OutputBaseFilename=RustWorkspace-setup
SetupIconFile=..\assets\workspace.ico
UninstallDisplayIcon={app}\RustWorkspace.exe
CloseApplications=no
RestartApplications=no
SetupMutex=RustWorkspace.Setup
AppMutex=Local\RustWorkspace.Running

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Binary}"; DestDir: "{app}"; DestName: "RustWorkspace.exe"; Flags: ignoreversion
Source: "..\assets\update.der"; DestDir: "{app}"; DestName: "update-key.der"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\RustWorkspace"; Filename: "{app}\RustWorkspace.exe"
Name: "{autodesktop}\RustWorkspace"; Filename: "{app}\RustWorkspace.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\RustWorkspace.exe"; Description: "{cm:LaunchProgram,RustWorkspace}"; Flags: postinstall nowait skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\RustWorkspace.next.exe"
Type: files; Name: "{app}\RustWorkspace.previous.exe"
