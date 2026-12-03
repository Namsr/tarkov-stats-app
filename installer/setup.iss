#define AppName "Tarkov Stats"
#define AppVersion "0.3.0"
#define SettingsKey "Software\TarkovStatsApp"

[Setup]
AppId=TarkovStatsApp
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Tarkov Stats
AppPublisherURL=https://tarkovstats.ru/
DefaultDirName={localappdata}\Programs\Tarkov Stats
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
MinVersion=10.0
WizardStyle=modern dark
SetupIconFile=tarkov-stats.ico
UninstallDisplayIcon={app}\tarkov-stats.ico
OutputDir=..\target\installer
OutputBaseFilename=TarkovStatsSetup
AppMutex=Local\TarkovStatsApp

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "watchgame"; Description: "Автоматически собирать рейды, когда запущен Tarkov"; GroupDescription: "Автозапуск"

[Files]
Source: "..\target\release\tarkov-stats-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "tarkov-stats.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userdesktop}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"
Name: "{userprograms}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"
Name: "{userstartup}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--watch-game"; IconFilename: "{app}\tarkov-stats.ico"; Tasks: watchgame

[InstallDelete]
Type: files; Name: "{userstartup}\Tarkov Stats.lnk"; Check: WatchDisabled

[Registry]
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "LogsPath"; ValueData: "{code:LogFolder}"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "WatchGame"; ValueData: "{code:WatchValue}"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Run]
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--watch-game"; Tasks: watchgame; Flags: nowait runhidden skipifsilent
Filename: "{app}\tarkov-stats-app.exe"; Description: "Открыть журнал Tarkov Stats"; Flags: postinstall nowait skipifsilent

[Code]
var
  LogsPage: TInputDirWizardPage;
  StartupHelp: TNewButton;

const
  StartupExplanation = 'При входе в Windows Tarkov Stats запускается в фоне.'#13#10 +
    'Он ждёт запуска игры, читает журналы во время рейдов и проверяет последние записи после выхода.'#13#10 +
    'Отключить запуск можно в параметрах Windows, в разделе «Автозагрузка».';

procedure ShowStartupHelp(Sender: TObject);
begin
  MsgBox(StartupExplanation, mbInformation, MB_OK);
end;

function GameLogsAt(const InstallPath: String): String;
var
  Root: String;
begin
  Result := '';
  Root := Trim(InstallPath);
  if Root = '' then Exit;
  Root := AddBackslash(RemoveQuotes(Root));
  if DirExists(Root + 'build\Logs') then
    Result := Root + 'build\Logs'
  else if DirExists(Root + 'Logs') then
    Result := Root + 'Logs';
end;

function VdfValue(Line: String; const Key: String): String;
var
  QuoteIndex: Integer;
begin
  Result := '';
  Line := Trim(Line);
  if Pos('"' + Key + '"', Line) <> 1 then Exit;
  Delete(Line, 1, Length(Key) + 2);
  Line := Trim(Line);
  if Pos('"', Line) <> 1 then Exit;
  Delete(Line, 1, 1);
  QuoteIndex := Pos('"', Line);
  if QuoteIndex > 0 then
    Result := Copy(Line, 1, QuoteIndex - 1);
end;

function SteamGameLogs(const LibraryRoot: String): String;
var
  SteamApps, InstallDir: String;
  Lines: TArrayOfString;
  I: Integer;
begin
  Result := '';
  if LibraryRoot = '' then Exit;
  SteamApps := AddBackslash(LibraryRoot) + 'steamapps\';
  if LoadStringsFromFile(SteamApps + 'appmanifest_3932890.acf', Lines) then
    for I := 0 to GetArrayLength(Lines) - 1 do
    begin
      InstallDir := VdfValue(Lines[I], 'installdir');
      if (InstallDir <> '') and (InstallDir <> '.') and (InstallDir <> '..') and
         (Pos('\', InstallDir) = 0) and (Pos('/', InstallDir) = 0) and
         (Pos(':', InstallDir) = 0) then
      begin
        Result := GameLogsAt(SteamApps + 'common\' + InstallDir);
        if Result <> '' then Exit;
      end;
    end;
  Result := GameLogsAt(SteamApps + 'common\Escape from Tarkov');
end;

function SteamLibraries(const SteamRoot: String): String;
var
  Lines: TArrayOfString;
  I: Integer;
  LibraryRoot: String;
begin
  Result := '';
  if SteamRoot = '' then Exit;
  Result := SteamGameLogs(SteamRoot);
  if Result <> '' then Exit;
  if LoadStringsFromFile(AddBackslash(SteamRoot) + 'steamapps\libraryfolders.vdf', Lines) then
    for I := 0 to GetArrayLength(Lines) - 1 do
    begin
      LibraryRoot := VdfValue(Lines[I], 'path');
      if LibraryRoot <> '' then
      begin
        StringChangeEx(LibraryRoot, '\\', '\', True);
        StringChangeEx(LibraryRoot, '/', '\', True);
        Result := SteamGameLogs(LibraryRoot);
        if Result <> '' then Exit;
      end;
    end;
end;

function UninstallLogs(Root: Integer; const Entry: String): String;
var
  InstallPath: String;
begin
  Result := '';
  if RegQueryStringValue(Root,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\' + Entry,
    'InstallLocation', InstallPath) then
    Result := GameLogsAt(InstallPath);
end;

function DetectLogs(): String;
var
  SteamRoot: String;
begin
  Result := UninstallLogs(HKLM64, 'Steam App 3932890');
  if Result = '' then Result := UninstallLogs(HKLM32, 'Steam App 3932890');
  if Result = '' then Result := UninstallLogs(HKCU, 'Steam App 3932890');
  if Result = '' then Result := UninstallLogs(HKLM32, 'EscapeFromTarkov');
  if Result = '' then Result := UninstallLogs(HKLM64, 'EscapeFromTarkov');
  if Result = '' then Result := UninstallLogs(HKCU, 'EscapeFromTarkov');
  if Result = '' then
    if RegQueryStringValue(HKCU, 'Software\Valve\Steam', 'SteamPath', SteamRoot) then
      Result := SteamLibraries(SteamRoot);
  if Result = '' then
    if RegQueryStringValue(HKLM32, 'Software\Valve\Steam', 'InstallPath', SteamRoot) then
      Result := SteamLibraries(SteamRoot);
  if Result = '' then Result := SteamLibraries(ExpandConstant('{pf32}\Steam'));
  if Result = '' then Result := SteamGameLogs(ExpandConstant('{sd}\SteamLibrary'));
  if Result = '' then Result := GameLogsAt(ExpandConstant('{sd}\Battlestate Games\Escape from Tarkov'));
end;

function ResolveLogFolder(const Choice: String): String;
var
  Candidate: String;
  Entry: TFindRec;
begin
  Result := '';
  Candidate := RemoveBackslashUnlessRoot(Trim(RemoveQuotes(Choice)));
  if not DirExists(Candidate) then Exit;
  if CompareText(ExtractFileName(Candidate), 'Logs') = 0 then
  begin
    Result := Candidate;
    Exit;
  end;
  if FindFirst(AddBackslash(Candidate) + 'log_*', Entry) then
  begin
    try
      repeat
        if (Entry.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
        begin
          Result := Candidate;
          Exit;
        end;
      until not FindNext(Entry);
    finally
      FindClose(Entry);
    end;
  end;
  Result := GameLogsAt(Candidate);
end;

procedure InitializeWizard();
var
  Suggested: String;
begin
  LogsPage := CreateInputDirPage(wpSelectDir, 'Папка логов Tarkov',
    'Выберите папку, из которой приложение будет читать рейды.',
    'Подойдёт папка Logs или папка установки Escape from Tarkov. Для Steam логи обычно лежат в build\Logs.',
    False, '');
  LogsPage.Add('');
  Suggested := ExpandConstant('{param:LOGSPATH|}');
  if Suggested = '' then
    RegQueryStringValue(HKCU, '{#SettingsKey}', 'LogsPath', Suggested);
  if Suggested = '' then Suggested := DetectLogs();
  LogsPage.Values[0] := Suggested;

  WizardForm.ShowHint := True;
  StartupHelp := TNewButton.Create(WizardForm);
  StartupHelp.Parent := WizardForm.FinishedPage;
  StartupHelp.Caption := '?';
  StartupHelp.Left := WizardForm.FinishedLabel.Left;
  StartupHelp.Top := WizardForm.FinishedPage.ClientHeight - ScaleY(35);
  StartupHelp.Width := ScaleX(34);
  StartupHelp.Height := ScaleY(26);
  StartupHelp.Hint := StartupExplanation;
  StartupHelp.ShowHint := True;
  StartupHelp.OnClick := @ShowStartupHelp;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Folder: String;
begin
  Result := True;
  if CurPageID <> LogsPage.ID then Exit;
  Folder := ResolveLogFolder(LogsPage.Values[0]);
  Result := Folder <> '';
  if Result then LogsPage.Values[0] := Folder
  else MsgBox('Укажите папку Logs игры. Если папки ещё нет, запустите Escape from Tarkov один раз.', mbError, MB_OK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if ResolveLogFolder(LogsPage.Values[0]) = '' then
    Result := 'Укажите существующую папку Logs игры.';
end;

function LogFolder(Param: String): String;
begin
  Result := ResolveLogFolder(LogsPage.Values[0]);
end;

function WatchDisabled(): Boolean;
begin
  Result := not WizardIsTaskSelected('watchgame');
end;

function WatchValue(Param: String): String;
begin
  if WatchDisabled() then Result := '0' else Result := '1';
end;
