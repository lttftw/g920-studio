; G920 Studio installer — Inno Setup 6.5+ (built with 6.7.3)
; Pure per-user install, no admin, GUI only (no xstctl), MIT license.
; Build: "%USERPROFILE%\AppData\Local\Programs\Inno Setup 6\ISCC.exe" installer\G920Studio.iss

#define MyAppName "G920 Studio"
#define MyAppVersion "0.6.1"
#define MyAppPublisher "G920 Studio contributors"
#define MyAppExeName "G920Studio.exe"
#define MyAppId "{{D9C4A7E2-3B61-4F8A-9E52-7A1C6D0B8F34}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppCopyright=Copyright (c) 2026 G920 Studio contributors · MIT License
VersionInfoVersion={#MyAppVersion}
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription=G920 Studio Setup
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
DefaultDirName={localappdata}\Programs\G920 Studio
DefaultGroupName=G920 Studio
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist\installer
OutputBaseFilename=G920Studio-Setup-0.6.1
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\G920Studio.exe
UninstallDisplayName={#MyAppName}
LicenseFile=payload\LICENSE.txt
WizardStyle=modern
AllowNoIcons=yes
Compression=lzma2/max
SolidCompression=yes
SetupLogging=yes
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes
UsePreviousTasks=yes

[Languages]
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "payload\G920Studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\LICENSE-LUCIDE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\LICENSE-GPUI-APACHE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\G920 Studio"; Filename: "{app}\G920Studio.exe"; WorkingDir: "{app}"; IconFilename: "{app}\G920Studio.exe"
Name: "{group}\G920 Studio 自述文件"; Filename: "{app}\README.txt"
Name: "{group}\卸载 G920 Studio"; Filename: "{uninstallexe}"
Name: "{autodesktop}\G920 Studio"; Filename: "{app}\G920Studio.exe"; WorkingDir: "{app}"; IconFilename: "{app}\G920Studio.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\G920Studio.exe"; Description: "{cm:LaunchProgram,G920 Studio}"; Flags: nowait postinstall skipifsilent
