#ifndef AppVersion
#define AppVersion "0.1.0"
#endif

[Setup]
AppId={{FE20E81E-53F2-4A29-B9D0-018D9C255F2D}
AppName=Inertial
AppVersion={#AppVersion}
AppPublisher=Inertial
AppPublisherURL=https://github.com/aethor1/inertial
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Inertial
DisableDirPage=auto
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
ChangesEnvironment=yes
CloseApplications=yes
Compression=lzma2/ultra64
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=Inertial-Setup-x64
UninstallDisplayIcon={app}\inertial.exe
MinVersion=10.0

[Files]
Source: "..\dist\Inertial\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "addtopath"; Description: "Add the inertial agent CLI to PATH"

[Icons]
Name: "{autoprograms}\Inertial"; Filename: "{app}\inertial.exe"
Name: "{autodesktop}\Inertial"; Filename: "{app}\inertial.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\inertial.exe"; Description: "Launch Inertial"; Flags: postinstall nowait skipifsilent

[Registry]
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial"; ValueType: string; ValueName: ""; ValueData: "Inertial"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\inertial.exe,0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\inertial.exe"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Inertial"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Browse the web with Inertial"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\inertial.exe,0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "InertialURL"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "InertialURL"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "InertialHTML"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "InertialHTML"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Inertial\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "Inertial"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Inertial"; ValueData: "Software\Clients\StartMenuInternet\Inertial\Capabilities"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\InertialURL"; ValueType: string; ValueName: ""; ValueData: "Inertial URL"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialURL"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialURL\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\inertial.exe,0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialURL\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\inertial.exe"" ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialHTML"; ValueType: string; ValueName: ""; ValueData: "Inertial HTML"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialHTML\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\inertial.exe,0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\InertialHTML\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\inertial.exe"" ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\DirectX\UserGpuPreferences"; ValueType: string; ValueName: "{app}\inertial.exe"; ValueData: "GpuPreference=1;"; Flags: uninsdeletevalue

[Code]
function PathHas(Dir: string): Boolean;
var
  Paths: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Paths) then Paths := '';
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') > 0;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Paths, Dir: string;
begin
  Dir := ExpandConstant('{app}\bin');
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') and not PathHas(Dir) then
  begin
    if not RegQueryStringValue(HKCU, 'Environment', 'Path', Paths) then Paths := '';
    if (Paths <> '') and (Copy(Paths, Length(Paths), 1) <> ';') then Paths := Paths + ';';
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Paths + Dir);
  end;
end;

procedure RemoveFromPath(Dir: string);
var
  Paths: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Paths) then exit;
  Paths := ';' + Paths + ';';
  P := Pos(';' + Uppercase(Dir) + ';', Uppercase(Paths));
  if P = 0 then exit;
  Delete(Paths, P, Length(Dir) + 1);
  Paths := Copy(Paths, 2, Length(Paths) - 2);
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Paths);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then RemoveFromPath(ExpandConstant('{app}\bin'));
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
  begin
    if MsgBox('Also delete your Inertial browsing data, settings, and mods?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    begin
      DelTree(ExpandConstant('{localappdata}\Inertial'), True, True, True);
      DelTree(ExpandConstant('{userappdata}\Inertial'), True, True, True);
    end;
  end;
end;
