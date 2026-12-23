; the exe to pack: release.ps1 can pass another with /DVibesExe=...
#ifndef VibesExe
  #define VibesExe "..\target\release\vibes.exe"
#endif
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
SetupIconFile=..\assets\vibes.ico
UninstallDisplayIcon={app}\Vibes.exe
UninstallDisplayName=Vibes
WizardStyle=modern
; Vibes is offered under "Open with" for music files: Explorer is told to look again
ChangesAssociations=yes
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=Vibes-{#AppVersion}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#VibesExe}"; DestDir: "{app}"; DestName: "Vibes.exe"; Flags: ignoreversion

[Registry]
; Vibes as a program that opens music: in "Open with" and Default apps, for this user only
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Vibes"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\DefaultIcon"; ValueType: string; ValueData: """{app}\Vibes.exe"",0"
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\shell\open\command"; ValueType: string; ValueData: """{app}\Vibes.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Vibes.Music"; ValueType: string; ValueData: "Music"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Vibes.Music"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Music"
Root: HKA; Subkey: "Software\Classes\Vibes.Music\DefaultIcon"; ValueType: string; ValueData: """{app}\Vibes.exe"",0"
Root: HKA; Subkey: "Software\Classes\Vibes.Music\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Vibes"
Root: HKA; Subkey: "Software\Classes\Vibes.Music\shell\open\command"; ValueType: string; ValueData: """{app}\Vibes.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".mp3"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.mp3\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".mp2"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.mp2\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".flac"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.flac\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".wav"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.wav\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".ogg"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.ogg\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".oga"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.oga\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".m4a"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.m4a\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".m4b"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.m4b\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".aac"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.aac\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".alac"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.alac\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".aif"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.aif\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".aiff"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.aiff\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".aifc"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.aifc\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".caf"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.caf\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\Vibes.exe\SupportedTypes"; ValueType: string; ValueName: ".mka"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\.mka\OpenWithProgids"; ValueType: string; ValueName: "Vibes.Music"; ValueData: ""; Flags: uninsdeletevalue

[Icons]
Name: "{autoprograms}\Vibes"; Filename: "{app}\Vibes.exe"
Name: "{autodesktop}\Vibes"; Filename: "{app}\Vibes.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Vibes.exe"; Description: "{cm:LaunchProgram,Vibes}"; Flags: nowait postinstall skipifsilent
; an update from inside Vibes runs this setup quietly: start Vibes again when it is done
Filename: "{app}\Vibes.exe"; Flags: nowait; Check: WizardSilent

[Code]
{ Same folder the app uses, including the VIBES_PROFILE variant for testing. }
function SettingsDir: String;
begin
  Result := ExpandConstant('{userappdata}\Vibes');
  if GetEnv('VIBES_PROFILE') <> '' then
    Result := Result + '-' + GetEnv('VIBES_PROFILE');
end;

{ Vibes must be closed first. Run from Vibes's updater (quietly), wait for it to close by itself;
  run by hand, ask. This replaces AppMutex, which can't wait. }
function InitializeSetup: Boolean;
var
  Waited: Integer;
begin
  Result := True;
  Waited := 0;
  while CheckForMutexes('VibesMusicPlayer') do
  begin
    if WizardSilent then
    begin
      if Waited >= 30000 then
      begin
        Result := False;
        Exit;
      end;
      Sleep(250);
      Waited := Waited + 250;
    end
    else if MsgBox('Vibes is running. Close it, then click OK to go on.', mbInformation, MB_OKCANCEL) = IDCANCEL then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and DirExists(SettingsDir) then
    if SuppressibleMsgBox('Also delete your Vibes settings and equalizer profiles?' + #13#10 + 'Your music files are never touched.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(SettingsDir, True, True, True);
end;