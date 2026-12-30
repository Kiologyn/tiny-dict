[Setup]
AppId=Kiologyn.TinyDict
AppName=TinyDict
AppVersion=0.1.0
DefaultDirName={localappdata}\Programs\TinyDict
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=dist
OutputBaseFilename=TinyDict-Setup-x64
SetupIconFile=mic.ico
UninstallDisplayIcon={app}\tiny-dict.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
AppMutex=Local\TinyDict.App
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "dist\TinyDict\tiny-dict.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\en-ru-uk.tzf.gz"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\tinylid.bin.gz"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\silero_vad.onnx.gz"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\LICENSE-SILERO"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\ThirdParty.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\README.ru.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\TinyDict\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\TinyDict"; Filename: "{app}\tiny-dict.exe"

[Run]
Filename: "{app}\tiny-dict.exe"; Description: "{cm:LaunchProgram,TinyDict}"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Value: String;
  Key: String;
begin
  Key := 'Software\Microsoft\Windows\CurrentVersion\Run';
  if (Step = usUninstall) and RegQueryStringValue(HKCU, Key, 'TinyDict', Value) then
    if Value = '"' + ExpandConstant('{app}\tiny-dict.exe') + '"' then
      RegDeleteValue(HKCU, Key, 'TinyDict');
end;
