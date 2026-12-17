; The Windows installer. Build it with Inno Setup's ISCC after
; packaging/windows/bundle.sh, with CHAT_APP_VERSION set.
#define AppVersion GetEnv("CHAT_APP_VERSION")

[Setup]
AppId={{17E41750-938F-489D-9C8B-8B387F91390C}
AppName=Chat App
AppVersion={#AppVersion}
AppVerName=Chat App {#AppVersion}
AppPublisher=Bob Vasic
AppPublisherURL=https://github.com/bobvasic/chat-app
DefaultDirName={autopf}\Chat App
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=ChatApp-Windows-Setup
SetupIconFile=..\..\data\icons\windows\io.github.bobvasic.ChatApp.ico
UninstallDisplayIcon={app}\bin\chat-app.exe
UninstallDisplayName=Chat App
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\dist\windows\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Chat App"; Filename: "{app}\bin\chat-app.exe"
Name: "{autodesktop}\Chat App"; Filename: "{app}\bin\chat-app.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\chat-app.exe"; Description: "{cm:LaunchProgram,Chat App}"; Flags: nowait postinstall skipifsilent
