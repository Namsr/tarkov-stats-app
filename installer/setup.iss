#ifdef Preview
#define AppName "Tarkov Stats Preview"
#else
#define AppName "Tarkov Stats"
#endif
#define AppVersion "0.5.0"
#define SettingsKey "Software\TarkovStatsApp"

[Setup]
#ifdef Preview
AppId=TarkovStatsWizardPreview
#else
AppId=TarkovStatsApp
#endif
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
#ifdef Preview
OutputBaseFilename=TarkovStatsPreview
DisableReadyPage=no
#else
OutputBaseFilename=TarkovStatsSetup
AppMutex=Local\TarkovStatsApp
#endif
ShowLanguageDialog=yes
LanguageDetectionMethod=none
UsePreviousLanguage=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
russian.AppLanguage=ru
english.AppLanguage=en
russian.WatchGame=Автоматически собирать рейды, когда запущен Tarkov
english.WatchGame=Automatically collect raids while Tarkov is running
russian.StartupGroup=Автозапуск
english.StartupGroup=Startup
russian.OpenJournal=Открыть журнал Tarkov Stats
english.OpenJournal=Open the Tarkov Stats journal
russian.LogsTitle=Папка логов Tarkov
english.LogsTitle=Tarkov logs folder
russian.LogsDescription=Выберите папку, из которой приложение будет читать рейды.
english.LogsDescription=Choose the folder where the app will read raid logs.
russian.LogsInstructions=Подойдёт папка Logs или папка установки Escape from Tarkov. Для Steam логи обычно лежат в build\Logs.
english.LogsInstructions=Choose the Logs folder or the Escape from Tarkov installation folder. Steam logs are usually in build\Logs.
russian.LogsMissing=Укажите папку Logs игры. Если папки ещё нет, запустите Escape from Tarkov один раз.
english.LogsMissing=Choose the game's Logs folder. If it does not exist yet, launch Escape from Tarkov once.
russian.LogsRequired=Укажите существующую папку Logs игры.
english.LogsRequired=Choose an existing game Logs folder.
russian.StartupHelp=При входе в Windows Tarkov Stats запускается в фоне.%nОн ждёт запуска игры, читает журналы во время рейдов и проверяет последние записи после выхода.%nОтключить запуск можно в параметрах Windows, в разделе «Автозагрузка».
english.StartupHelp=Tarkov Stats starts in the background when you sign in to Windows.%nIt waits for the game, reads logs during raids, and checks for final entries after you exit.%nYou can turn this off under Startup in Windows Settings.

russian.Privacy=Данные и распознавание
english.Privacy=Data and recognition
russian.Choices=Отметьте нужные функции. Без передачи данных журнал работает локально.
english.Choices=Select features. Leave sharing off to keep the journal offline.
russian.CaptionOCR=Распознавать исход по окну Tarkov после рейда
english.CaptionOCR=Read the raid outcome from the Tarkov window
russian.Combat=Сохранять локально имена, оружие и статистику убийств
english.Combat=Save names, weapons and kill stats locally
russian.BG=Захватывать окно игры после Alt+Tab (до 90 секунд)
english.BG=Capture the game after Alt+Tab (up to 90 seconds)
russian.Border=Запросить у Windows захват без жёлтой рамки
english.Border=Ask Windows to hide the yellow capture border
russian.Sharing=Передавать рейды сайту и показывать общий рейтинг
english.Sharing=Share raids with the website and show overall rankings
russian.RemoveLogs=Удалять импортированные логи Tarkov после выхода из игры
english.RemoveLogs=Remove imported Tarkov logs after the game exits
russian.Days=Срок хранения логов в днях
english.Days=Log retention in days
russian.InMemory=Снимки обрабатываются в памяти. История рейдов остаётся на ПК.
english.InMemory=Images stay in memory. Raid history is kept on this PC.
russian.Requires=Сначала выберите распознавание исхода или статистики.
english.Requires=Enable outcome or statistics recognition first.

[Tasks]
Name: "watchgame"; Description: "{cm:WatchGame}"; GroupDescription: "{cm:StartupGroup}"

[Files]
Source: "..\target\release\tarkov-stats-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "tarkov-stats.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\map-thumbnails\LICENSE.md"; DestDir: "{app}"; DestName: "Map-Thumbnails-License.md"

[Icons]
Name: "{userdesktop}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"; Check: FreshSettings
Name: "{userprograms}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"; Check: FreshSettings
[InstallDelete]
Type: files; Name: "{userstartup}\Tarkov Stats.lnk"; Check: FreshSettings

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "TarkovStatsApp"; ValueData: """{app}\tarkov-stats-app.exe"" --watch-game"; Tasks: watchgame; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "TarkovStatsApp"; Check: FreshSettings and WatchDisabled; Flags: deletevalue
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "RaidOCR"; ValueData: "{code:Choice|0}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "CombatOCR"; ValueData: "{code:Choice|1}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "BackgroundOCR"; ValueData: "{code:Choice|2}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "Borderless"; ValueData: "{code:Choice|3}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "SyncEnabled"; ValueData: "{code:Choice|4}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "SyncConsentV2"; ValueData: "0"; Flags: uninsdeletevalue; Check: FreshSettings and NoSharing
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "CleanupEnabled"; ValueData: "{code:Choice|5}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "RetentionDays"; ValueData: "{code:Choice|6}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "LogsPath"; ValueData: "{code:LogFolder}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "WatchGame"; ValueData: "{code:WatchValue}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "Language"; ValueData: "{cm:AppLanguage}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings

[Run]
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--request-borderless"; Check: WantBorder; Flags: waituntilterminated skipifsilent
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--watch-game"; Tasks: watchgame; Flags: nowait runhidden skipifsilent
Filename: "{app}\tarkov-stats-app.exe"; Description: "{cm:OpenJournal}"; Flags: postinstall nowait skipifsilent

[Code]
var
  LogsPage: TInputDirWizardPage;
  StartupHelp: TNewButton;
  Prefs: TInputOptionWizardPage;
  Days: TNewComboBox;
  DaysLabel: TNewStaticText;

function FreshSettings(): Boolean;
begin
  Result := ExpandConstant('{param:APPUPDATE|0}') <> '1';
end;

function NoSharing(): Boolean;
begin
  Result := not Prefs.Values[4];
end;

function ReadChoice(Name: String): Boolean;
var N: Cardinal;
begin
  Result := RegQueryDWordValue(HKCU, '{#SettingsKey}', Name, N) and (N = 1);
end;

function WantBorder(): Boolean;
begin
  Result := Prefs.Values[3] and not ReadChoice('Borderless');
end;

function Choice(Param: String): String;
begin
  if Param = '6' then Result := Days.Text
  else if (Param = '3') and WantBorder() then Result := '0'
  else if Prefs.Values[StrToInt(Param)] then Result := '1' else Result := '0';
end;


procedure ShowStartupHelp(Sender: TObject);
begin
  MsgBox(ExpandConstant('{cm:StartupHelp}'), mbInformation, MB_OK);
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
  SavedDays: Cardinal;
begin
  LogsPage := CreateInputDirPage(wpSelectDir, CustomMessage('LogsTitle'),
    CustomMessage('LogsDescription'), CustomMessage('LogsInstructions'), False, '');
  LogsPage.Add('');
  Suggested := ExpandConstant('{param:LOGSPATH|}');
  if Suggested = '' then
    RegQueryStringValue(HKCU, '{#SettingsKey}', 'LogsPath', Suggested);
  if Suggested = '' then Suggested := DetectLogs();
  LogsPage.Values[0] := Suggested;

  Prefs := CreateInputOptionPage(LogsPage.ID, CustomMessage('Privacy'), CustomMessage('Choices'), CustomMessage('InMemory'), False, False);
  Prefs.Add(CustomMessage('CaptionOCR'));
  Prefs.Add(CustomMessage('Combat'));
  Prefs.Add(CustomMessage('BG'));
  Prefs.Add(CustomMessage('Border'));
  Prefs.Add(CustomMessage('Sharing'));
  Prefs.Add(CustomMessage('RemoveLogs'));
  Prefs.CheckListBox.Height := Prefs.SurfaceHeight - Prefs.CheckListBox.Top - ScaleY(40);
  Prefs.Values[0] := ReadChoice('RaidOCR');
  Prefs.Values[1] := ReadChoice('CombatOCR');
  Prefs.Values[2] := ReadChoice('BackgroundOCR');
  Prefs.Values[3] := ReadChoice('Borderless');
  Prefs.Values[4] := True; // Suggested only; APP requires explicit v2 confirmation before sharing.
  Prefs.Values[5] := ReadChoice('CleanupEnabled');
  DaysLabel := TNewStaticText.Create(Prefs);
  DaysLabel.Parent := Prefs.Surface;
  DaysLabel.Top := Prefs.SurfaceHeight - ScaleY(29);
  DaysLabel.Caption := CustomMessage('Days');
  Days := TNewComboBox.Create(Prefs);
  Days.Parent := Prefs.Surface;
  Days.Style := csDropDownList;
  Days.Width := ScaleX(92);
  Days.Left := Prefs.SurfaceWidth - Days.Width;
  Days.Top := Prefs.SurfaceHeight - ScaleY(33);
  Days.Items.Add('3');
  Days.Items.Add('7');
  Days.Items.Add('14');
  Days.Items.Add('30');
  Days.ItemIndex := 1;
  if RegQueryDWordValue(HKCU, '{#SettingsKey}', 'RetentionDays', SavedDays) then
    if Days.Items.IndexOf(IntToStr(SavedDays)) >= 0 then Days.ItemIndex := Days.Items.IndexOf(IntToStr(SavedDays));
  WizardForm.ShowHint := True;
  StartupHelp := TNewButton.Create(WizardForm);
  StartupHelp.Parent := WizardForm.FinishedPage;
  StartupHelp.Caption := '?';
  StartupHelp.Left := WizardForm.FinishedLabel.Left;
  StartupHelp.Top := WizardForm.FinishedPage.ClientHeight - ScaleY(35);
  StartupHelp.Width := ScaleX(34);
  StartupHelp.Height := ScaleY(26);
  StartupHelp.Hint := ExpandConstant('{cm:StartupHelp}');
  StartupHelp.ShowHint := True;
  StartupHelp.OnClick := @ShowStartupHelp;
end;

#ifdef Preview
procedure CurPageChanged(CurPageID: Integer);
begin
  WizardForm.NextButton.Enabled := CurPageID <> wpReady;
end;
#endif

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Folder: String;
begin
  Result := True;
  if (CurPageID = Prefs.ID) and (Prefs.Values[2] or Prefs.Values[3]) and not (Prefs.Values[0] or Prefs.Values[1]) then begin
    MsgBox(CustomMessage('Requires'), mbInformation, MB_OK);
    Result := False;
    Exit;
  end;
#ifdef Preview
  Result := CurPageID <> wpReady;
  Exit;
#endif
  if not FreshSettings() then Exit;
  if CurPageID <> LogsPage.ID then Exit;
  Folder := ResolveLogFolder(LogsPage.Values[0]);
  Result := Folder <> '';
  if Result then LogsPage.Values[0] := Folder
  else MsgBox(CustomMessage('LogsMissing'), mbError, MB_OK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
#ifdef Preview
  Result := 'Preview only';
  Exit;
#endif
  Result := '';
  if FreshSettings() and (ResolveLogFolder(LogsPage.Values[0]) = '') then
    Result := CustomMessage('LogsRequired');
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
