; Orbit Moments installer (Inno Setup 7). Build with installer/build.ps1.
#ifndef AppExe
  #error Pass /DAppExe with the path to the release OrbitMoments.exe
#endif
#ifndef FFmpegDir
  #error Pass /DFFmpegDir with the folder holding ffmpeg.exe and LICENSE
#endif
#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif
#ifdef QaBuild
  #define AppId "OrbitMoments.InstallerQA." + QaId
  #define AppName "Orbit Moments QA " + QaId
  #define OutputName "Orbit-Moments-QA-Setup"
  #define RunName "OrbitMomentsQA" + QaId
#else
  #define AppId "OrbitMoments.Windows"
  #define AppName "Orbit Moments"
  #define OutputName "Orbit-Moments-" + AppVersion + "-Setup"
  #define RunName "OrbitMoments"
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Orbit
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
DisableReadyPage=yes
UsePreviousAppDir=yes
WizardStyle=modern dark windows11 includetitlebar
WizardBackColor=#191a1f
WizardResizable=no
SetupIconFile=..\assets\icon.ico
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\OrbitMoments.exe
OutputBaseFilename={#OutputName}
Compression=lzma2/ultra64
SolidCompression=yes
LZMANumBlockThreads=4
CloseApplications=yes
RestartApplications=no
SetupLogging=yes
ShowLanguageDialog=auto
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
VersionInfoVersion={#AppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "polish"; MessagesFile: "compiler:Languages\Polish.isl"

[CustomMessages]
english.Launch=Launch Orbit Moments
polish.Launch=Uruchom Orbit Moments
english.Autostart=Start Orbit Moments with Windows (in the tray)
polish.Autostart=Uruchamiaj Orbit Moments z Windows (w zasobniku)
english.NoWebView=Orbit Moments needs the Microsoft Edge WebView2 Runtime. It will be installed now.
polish.NoWebView=Orbit Moments potrzebuje Microsoft Edge WebView2 Runtime. Zostanie teraz zainstalowany.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "autostart"; Description: "{cm:Autostart}"

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "OrbitMoments.exe"; Flags: ignoreversion
Source: "{#FFmpegDir}\ffmpeg.exe"; DestDir: "{app}\ffmpeg"; Flags: ignoreversion
Source: "{#FFmpegDir}\LICENSE"; DestDir: "{app}\ffmpeg"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
#ifdef WebView2Bootstrapper
Source: "{#WebView2Bootstrapper}"; DestDir: "{tmp}"; DestName: "MicrosoftEdgeWebview2Setup.exe"; Flags: deleteafterinstall; Check: NeedsWebView2
#endif

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\OrbitMoments.exe"; AppUserModelID: "Orbit.Moments"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\OrbitMoments.exe"; AppUserModelID: "Orbit.Moments"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#RunName}"; ValueData: """{app}\OrbitMoments.exe"" --tray"; Tasks: autostart; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#RunName}"; Flags: uninsdeletevalue dontcreatekey

[Run]
#ifdef WebView2Bootstrapper
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "WebView2"; Check: NeedsWebView2; Flags: waituntilterminated
#endif
Filename: "{app}\OrbitMoments.exe"; Description: "{cm:Launch}"; Flags: nowait postinstall skipifsilent

#ifndef QaBuild
[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM OrbitMoments.exe /F"; Flags: runhidden; RunOnceId: "StopMoments"
#endif

[Code]
function NeedsWebView2: Boolean;
var v: String;
begin
  Result := not (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', v) and (v <> '') and (v <> '0.0.0.0'))
    and not (RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', v) and (v <> '') and (v <> '0.0.0.0'));
end;
