; Inno Setup script. Run ..\release.ps1, which builds the exe first and passes the version.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6B0C7C0E-3B0B-4C55-9C35-8E2F5A7D41B6}
AppName=Vibes
AppVersion={#AppVersion}
AppVerName=Vibes {#AppVersion}
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Vibes setup
DefaultDirName={autopf}\Vibes
DisableProgramGroupPage=yes
; per user, so no administrator prompt
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
AppMutex=VibesMusicPlayer
SetupIconFile=..\assets\vibes.ico
UninstallDisplayIcon={app}\Vibes.exe
UninstallDisplayName=Vibes
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=Vibes-{#AppVersion}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\vibes.exe"; DestDir: "{app}"; DestName: "Vibes.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Vibes"; Filename: "{app}\Vibes.exe"
Name: "{autodesktop}\Vibes"; Filename: "{app}\Vibes.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Vibes.exe"; Description: "{cm:LaunchProgram,Vibes}"; Flags: nowait postinstall skipifsilent

[Code]
{ Same folder the app uses, including the VIBES_PROFILE variant for testing. }
function SettingsDir: String;
begin
  Result := ExpandConstant('{userappdata}\Vibes');
  if GetEnv('VIBES_PROFILE') <> '' then
    Result := Result + '-' + GetEnv('VIBES_PROFILE');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and DirExists(SettingsDir) then
    if SuppressibleMsgBox('Also delete your Vibes settings and equalizer profiles?' + #13#10 + 'Your music files are never touched.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(SettingsDir, True, True, True);
end;