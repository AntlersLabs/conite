; Conite's per-user Windows installer.
; Build: iscc /DMyAppVersion=0.1.0 conite.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.1.11"
#endif

#ifndef SourceRoot
  #define SourceRoot "..\..\.."
#endif

#define MyAppName "Conite"
#define MyAppPublisher "Antlers Labs"
#define MyAppURL "https://github.com/AntlersLabs/conite"
#define MyAppExeName "conite.exe"

[Setup]
AppId={{A591070A-560C-4CBF-84DE-18525FBA11EF}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DisableProgramGroupPage=yes
LicenseFile={#SourceRoot}\LICENSE
PrivilegesRequired=lowest
OutputDir={#SourceRoot}\dist
OutputBaseFilename=conite-{#MyAppVersion}-windows-x86_64-setup
SetupIconFile={#SourceRoot}\apps\desktop\assets\conite.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceRoot}\target\release\conite.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\LICENSE.opencode-rune"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\apps\desktop\assets\conite.svg"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
