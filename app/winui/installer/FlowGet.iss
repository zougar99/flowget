#define AppName "FlowGet"
#define AppVersion "0.8.0"
#ifndef SourceDir
  #define SourceDir "app\winui\artifacts\publish"
#endif
#ifndef OutputDir
  #define OutputDir "app\winui\artifacts"
#endif
#ifndef IconFile
  #define IconFile "app\src-tauri\icons\icon.ico"
#endif

[Setup]
AppId={{CF7DFE56-6BE9-4B2A-9ED7-23B415BBEA7D}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=FlowGet
SetupIconFile={#IconFile}
DefaultDirName={autopf}\FlowGet
DefaultGroupName=FlowGet
UninstallDisplayIcon={app}\FlowGet.WinUI.exe
OutputDir={#OutputDir}
OutputBaseFilename=FlowGet-Setup
ArchitecturesInstallIn64BitMode=x64
PrivilegesRequired=admin
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\FlowGet"; Filename: "{app}\FlowGet.WinUI.exe"
Name: "{autodesktop}\FlowGet"; Filename: "{app}\FlowGet.WinUI.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\FlowGet.WinUI.exe"; Description: "Launch FlowGet"; Flags: postinstall nowait skipifsilent
