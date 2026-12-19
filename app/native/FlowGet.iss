#ifndef SourceDir
  #error SourceDir must point to the directory containing flowget.exe
#endif
#ifndef OutputDir
  #error OutputDir must point to the installer output directory
#endif
#ifndef IconFile
  #error IconFile must point to the FlowGet icon
#endif

[Setup]
AppId={{CF7DFE56-6BE9-4B2A-9ED7-23B415BBEA7D}
AppName=FlowGet
AppVersion=0.8.1
AppPublisher=FlowGet
SetupIconFile={#IconFile}
DefaultDirName={autopf}\FlowGet
DefaultGroupName=FlowGet
UninstallDisplayIcon={app}\flowget.exe
OutputDir={#OutputDir}
OutputBaseFilename=FlowGet-Setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#SourceDir}\flowget.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\opengl32.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\libgallium_wgl.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\third_party\*"; DestDir: "{app}\third_party"; Flags: ignoreversion recursesubdirs createallsubdirs

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Icons]
Name: "{group}\FlowGet"; Filename: "{app}\flowget.exe"
Name: "{autodesktop}\FlowGet"; Filename: "{app}\flowget.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\flowget.exe"; Description: "Launch FlowGet"; Flags: postinstall nowait skipifsilent
