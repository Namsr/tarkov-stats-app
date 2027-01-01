#include "..\target\notices\lock-sha.iss"
#if LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\Cargo.lock")) != NoticeLockSHA
#error Package input changed. Run python installer/prepare-notices.py before packaging.
#endif
#if LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\Cargo.toml")) != NoticeManifestSHA
#error Package input changed. Run python installer/prepare-notices.py before packaging.
#endif
#if LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\target\release\tarkov-stats-app.exe")) != NoticeExeSHA
#error Package input changed. Run python installer/prepare-notices.py before packaging.
#endif
#if LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\target\notices\Rust-Crates.txt")) != NoticeCratesSHA
#error Package input changed. Run python installer/prepare-notices.py before packaging.
#endif
#if LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\target\notices\COPYRIGHT-library.html")) != NoticeStdSHA
#error Package input changed. Run python installer/prepare-notices.py before packaging.
#endif
#ifdef Preview
#define AppName "Tarkov Stats Preview"
#else
#define AppName "Tarkov Stats"
#endif
#define AppVersion "0.6.3"
#define PrivacyNoticeSHA LowerCase(GetSHA256OfFile(AddBackslash(SourcePath) + "..\PRIVACY.md"))
#ifdef Preview
#define SettingsKey "Software\TarkovStatsWizardPreview"
#else
#define SettingsKey "Software\TarkovStatsApp"
#endif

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
LanguageDetectionMethod=uilanguage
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
russian.Choices=Настройки сбора данных. Оригинальные логи Tarkov доступны только для чтения.
english.Choices=Choose how to collect raid data. Original Tarkov logs are read-only.
russian.CaptionOCR=Распознавать данные рейда (выживание, убийства, статистика)
english.CaptionOCR=Read raid data (survival, kills, statistics)
russian.Combat=Распознавать имена, оружие и дистанцию
english.Combat=Read names, weapons and kill distances
russian.Capture=Захват окна игры до 90 секунд после рейда, даже после Alt+Tab. По умолчанию снимки не сохраняются. В конце установки можно выбрать, скрывать ли жёлтую рамку.
english.Capture=Capture lasts up to 90 seconds after a raid, even after Alt+Tab. Images are not saved by default. You can choose whether to hide the yellow border at the end of Setup.
russian.ShareNew=Делиться статистикой рейдов и активности
english.ShareNew=Share raid and activity statistics
russian.Local=Для общей статистики Tarkov Stats: временный ID установки и ежедневная активность, даже без рейдов.
english.Local=For Tarkov Stats community statistics: temporary installation ID and daily activity, even without raids.
russian.ShareAllow=Разрешить отправку
english.ShareAllow=Allow sharing
russian.ShareKeep=Оставить локально
english.ShareKeep=Keep local

russian.SharePolicy=Политика приватности…
english.SharePolicy=Privacy notice…
russian.PolicyClose=Закрыть
english.PolicyClose=Close
russian.PolicyError=Не удалось открыть встроенную политику приватности. Повторите запуск установщика.
english.PolicyError=Could not open the included privacy notice. Restart Setup and try again.

russian.ClearData=Удалить с этого ПК журнал рейдов, настройки, калибровку, тестовые снимки и логи Tarkov Stats?%n%nОтменить это действие нельзя. Логи игры, отдельные резервные копии и уже отправленные данные сохранятся.%n%nНажмите «Нет», чтобы оставить журнал на ПК.
english.ClearData=Delete the local journal, preferences, calibration, test captures and Tarkov Stats logs?%n%nThis cannot be undone. Game logs, separate backups and previously shared data will be kept.%n%nChoose No to keep the journal on this PC.
russian.DataLeft=Не все данные удалось удалить. Проверьте папку TarkovStatsApp в LocalAppData.
english.DataLeft=Some files could not be removed. Check the TarkovStatsApp folder in LocalAppData.

[Tasks]
Name: "watchgame"; Description: "{cm:WatchGame}"; GroupDescription: "{cm:StartupGroup}"

[Files]
Source: "..\target\release\tarkov-stats-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "tarkov-stats.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\map-thumbnails\LICENSE.md"; DestDir: "{app}"; DestName: "Map-Thumbnails-License.md"
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\PRIVACY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\PRIVACY.md"; DestName: "TarkovStats-Privacy-Notice.md"; Flags: dontcopy noencryption
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\notices\Rust-Crates.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\target\notices\COPYRIGHT-library.html"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userdesktop}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"; Check: FreshSettings
Name: "{userprograms}\Tarkov Stats"; Filename: "{app}\tarkov-stats-app.exe"; IconFilename: "{app}\tarkov-stats.ico"; Check: FreshSettings
[InstallDelete]
Type: files; Name: "{userstartup}\Tarkov Stats.lnk"; Check: FreshSettings

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "TarkovStatsApp"; ValueData: """{app}\tarkov-stats-app.exe"" --watch-game"; Tasks: watchgame; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "TarkovStatsApp"; Check: FreshSettings and WatchDisabled; Flags: deletevalue
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "AggregateExchangeV7"; ValueData: "{code:SetupShareValue}"; Check: ExchangeChoiceConfirmed
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "RaidOCR"; ValueData: "{code:Choice|0}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "CombatOCR"; ValueData: "{code:Choice|1}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "CombatDetails"; ValueData: "{code:Choice|7}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "BackgroundOCR"; ValueData: "{code:Choice|2}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: none; ValueName: "BorderPromptV1"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "Borderless"; ValueData: "{code:Choice|3}"; Flags: uninsdeletevalue; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "LogsPath"; ValueData: "{code:LogFolder}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: dword; ValueName: "WatchGame"; ValueData: "{code:WatchValue}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings
Root: HKCU; Subkey: "{#SettingsKey}"; ValueType: string; ValueName: "Language"; ValueData: "{cm:AppLanguage}"; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: FreshSettings

[Run]
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--initialize-journal"; Flags: waituntilterminated runhidden; Check: FreshSettings
#ifndef Preview
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--request-borderless"; Check: WantBorder; Flags: waituntilterminated skipifsilent
#endif
Filename: "{app}\tarkov-stats-app.exe"; Parameters: "--watch-game"; Tasks: watchgame; Flags: nowait runhidden skipifsilent
Filename: "{app}\tarkov-stats-app.exe"; Description: "{cm:OpenJournal}"; Flags: postinstall nowait skipifsilent

[Code]
var
  LogsPage: TInputDirWizardPage;
  StartupHelp, SharePolicy, ShareAllow, ShareKeep: TNewButton;
  Prefs: TWizardPage;
  Recognition, Details, ShareNew: TNewCheckBox;
  IncludeDetails, ShareReviewed, ShareAllowed, SharePageActive, SharePolicyAvailable, SharePolicyBroken: Boolean;
  ShareReviewedAt: String;
  SavedBackLeft: Integer;
  SavedNextDefault: Boolean;
type
  TShareSystemTime = record
    Year, Month, DayOfWeek, Day, Hour, Minute, Second, Millis: Word;
  end;
procedure GetShareSystemTime(var T: TShareSystemTime);
  external 'GetSystemTime@kernel32.dll stdcall';
function SetupShareValue(Param: String): String;
begin if ShareAllowed then Result := 'accept:' + ShareReviewedAt else Result := 'decline'; end;
function ExchangeChoiceConfirmed(): Boolean;
begin
  Result := ShareReviewed and not WizardSilent and (ExpandConstant('{param:APPUPDATE|0}') <> '1');
end;

function FreshSettings(): Boolean;
begin
  Result := ExpandConstant('{param:APPUPDATE|0}') <> '1';
end;

function ReadChoice(Name: String): Boolean;
var N: Cardinal;
begin
  Result := RegQueryDWordValue(HKCU, '{#SettingsKey}', Name, N) and (N = 1);
end;

function WantBorder(): Boolean;
begin
  Result := FreshSettings() and Recognition.Checked and not ReadChoice('Borderless');
end;

function Choice(Param: String): String;
var Selected: Boolean;
begin
  Selected := Recognition.Checked;
  if Param = '3' then Selected := Selected and ReadChoice('Borderless')
  else if Param = '7' then Selected := IncludeDetails;
  if Selected then Result := '1' else Result := '0';
end;

procedure UpdateOptions(Sender: TObject);
begin
  if (Sender = Details) and Recognition.Checked then IncludeDetails := Details.Checked;
  Details.Enabled := Recognition.Checked;
  Details.Checked := Recognition.Checked and IncludeDetails;
end;

function OptionBox(Key: String; X, Y: Integer): TNewCheckBox;
begin
  Result := TNewCheckBox.Create(Prefs);
  Result.Parent := Prefs.Surface;
  Result.Left := ScaleX(X);
  Result.Top := ScaleY(Y);
  Result.Width := Prefs.SurfaceWidth - Result.Left;
  Result.Height := ScaleY(22);
  Result.Caption := CustomMessage(Key);
end;

procedure Note(Key: String; Y, H: Integer);
var LabelText: TNewStaticText;
begin
  LabelText := TNewStaticText.Create(Prefs);
  LabelText.Parent := Prefs.Surface;
  LabelText.AutoSize := False;
  LabelText.WordWrap := True;
  LabelText.Left := ScaleX(20);
  LabelText.Top := ScaleY(Y);
  LabelText.Width := Prefs.SurfaceWidth - LabelText.Left;
  LabelText.Height := ScaleY(H);
  LabelText.Caption := CustomMessage(Key);
end;

function LoadSharePolicy(var Policy: String): Boolean;
var Raw: AnsiString; Path: String;
begin
  Result := False;
  try
    Path := ExpandConstant('{tmp}\TarkovStats-Privacy-Notice.md');
    if not FileExists(Path) then ExtractTemporaryFile('TarkovStats-Privacy-Notice.md');
    if CompareText(GetSHA256OfFile(Path), '{#PrivacyNoticeSHA}') <> 0 then Exit;
    if not LoadStringFromFile(Path, Raw) then Exit;
    Policy := UTF8Decode(Raw);
    Result := (Pos('## English', Policy) > 0) and (Pos('## Русский', Policy) > 0);
  except
    Result := False;
  end;
end;

procedure PolicyFailed();
begin
  SharePolicyAvailable := False;
  SharePolicyBroken := True;
  ShareAllow.Enabled := False;
  MsgBox(CustomMessage('PolicyError'), mbError, MB_OK);
end;

procedure ShowSharePolicy(Sender: TObject);
var
  Form: TSetupForm;
  Memo: TNewMemo;
  CloseButton: TNewButton;
  Policy: String;
  RussianAt: Integer;
begin
  if not SharePolicyAvailable or not LoadSharePolicy(Policy) then begin
    PolicyFailed();
    Exit;
  end;
  RussianAt := Pos('## Русский', Policy);
  if RussianAt > 0 then begin
    if ActiveLanguage() = 'russian' then
      Policy := Copy(Policy, RussianAt, Length(Policy))
    else Policy := Copy(Policy, 1, RussianAt - 1);
  end;
  { Present the exact bundled notice as readable plain text, without Markdown markers. }
  StringChangeEx(Policy, #13#10, #10, True);
  StringChangeEx(Policy, #10, #13#10, True);
  StringChangeEx(Policy, '**', '', True);
  StringChangeEx(Policy, '## ', '', True);
  StringChangeEx(Policy, '# ', '', True);
  try
    Form := CreateCustomForm(ScaleX(548), ScaleY(380), False, True);
    try
      Form.Caption := CustomMessage('SharePolicy');
    Memo := TNewMemo.Create(Form);
    Memo.Parent := Form;
    Memo.Left := ScaleX(12);
    Memo.Top := ScaleY(12);
    Memo.Width := Form.ClientWidth - ScaleX(24);
    Memo.Height := Form.ClientHeight - ScaleY(57);
    Memo.ScrollBars := ssVertical;
    Memo.WordWrap := True;
    Memo.ReadOnly := True;
    Memo.Text := Policy;
    CloseButton := TNewButton.Create(Form);
    CloseButton.Parent := Form;
    CloseButton.Caption := CustomMessage('PolicyClose');
    CloseButton.Top := Form.ClientHeight - ScaleY(34);
    CloseButton.Width := Form.CalculateButtonWidth([CloseButton.Caption]);
    CloseButton.Left := Form.ClientWidth - CloseButton.Width - ScaleX(12);
    CloseButton.Height := ScaleY(23);
    CloseButton.ModalResult := mrOk;
    CloseButton.Default := True;
    CloseButton.Cancel := True;
    Form.ActiveControl := Memo;
    Form.FlipAndCenterIfNeeded(True, WizardForm, False);
      Form.ShowModal();
    finally
      Form.Free();
    end;
  except
    PolicyFailed();
  end;
end;

procedure ConfirmShare(Sender: TObject);
var T: TShareSystemTime; Policy: String;
begin
  { The checkbox is only a displayed preference; neither a checked default
    nor the ordinary Next action authorizes a transfer. The two dedicated
    actions are the only way to record a choice on this visible page. }
  if not SharePageActive or WizardSilent or not FreshSettings() then Exit;
  if (Sender <> ShareAllow) and (Sender <> ShareKeep) then Exit;
  if Sender = ShareAllow then begin
    if not SharePolicyAvailable or not LoadSharePolicy(Policy) then begin
      PolicyFailed();
      Exit;
    end;
  end;
  ShareAllowed := Sender = ShareAllow;
  ShareNew.Checked := ShareAllowed;
  GetShareSystemTime(T);
  ShareReviewedAt := Format('%.4d-%.2d-%.2dT%.2d:%.2d:%.2d.%.3dZ', [T.Year,T.Month,T.Day,T.Hour,T.Minute,T.Second,T.Millis]);
  ShareReviewed := True;
  { Advance through the normal wizard, but authorization comes only from
    the explicit action above, never from generic navigation. }
  WizardForm.NextButton.OnClick(WizardForm.NextButton);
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
  if Result = '' then
    if RegQueryStringValue(HKLM64, 'Software\Valve\Steam', 'InstallPath', SteamRoot) then
      Result := SteamLibraries(SteamRoot);
  if Result = '' then Result := SteamLibraries(ExpandConstant('{pf32}\Steam'));
  if Result = '' then Result := SteamGameLogs(ExpandConstant('{sd}\SteamLibrary'));
  if Result = '' then Result := GameLogsAt(ExpandConstant('{sd}\Battlestate Games\EFT'));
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
  Existing: Cardinal;
  ExistingShare: String;
begin
  LogsPage := CreateInputDirPage(wpSelectDir, CustomMessage('LogsTitle'),
    CustomMessage('LogsDescription'), CustomMessage('LogsInstructions'), False, '');
  LogsPage.Add('');
  Suggested := ExpandConstant('{param:LOGSPATH|}');
  if Suggested = '' then
    if RegQueryStringValue(HKCU, '{#SettingsKey}', 'LogsPath', Suggested) then
      Suggested := ResolveLogFolder(Suggested);
  if Suggested = '' then Suggested := DetectLogs();
  LogsPage.Values[0] := Suggested;

  Prefs := CreateCustomPage(LogsPage.ID, CustomMessage('Privacy'), CustomMessage('Choices'));
  Recognition := OptionBox('CaptionOCR', 0, 0);
  Recognition.Checked := (not RegValueExists(HKCU, '{#SettingsKey}', 'RaidOCR') and
    not RegValueExists(HKCU, '{#SettingsKey}', 'CombatOCR')) or ReadChoice('RaidOCR') or ReadChoice('CombatOCR');
  Details := OptionBox('Combat', 20, 23);
  if RegQueryDWordValue(HKCU, '{#SettingsKey}', 'CombatDetails', Existing) then
    IncludeDetails := Existing = 1
  else IncludeDetails := not RegValueExists(HKCU, '{#SettingsKey}', 'CombatOCR') or ReadChoice('CombatOCR');
  Note('Capture', 48, 52);
  ShareNew := OptionBox('ShareNew', 0, 100);
  if RegQueryStringValue(HKCU, '{#SettingsKey}', 'AggregateExchangeV7', ExistingShare) then
    ShareNew.Checked := (ExistingShare = 'on') or (Pos('accept:', ExistingShare) = 1)
  else ShareNew.Checked := True;
  Note('Local', 127, 34);
  SharePolicy := TNewButton.Create(Prefs);
  SharePolicy.Parent := Prefs.Surface;
  SharePolicy.Left := ScaleX(20);
  SharePolicy.Top := ScaleY(164);
  SharePolicy.Width := ScaleX(180);
  SharePolicy.Height := ScaleY(23);
  SharePolicy.Caption := CustomMessage('SharePolicy');
  SharePolicy.OnClick := @ShowSharePolicy;
  ShareAllow := TNewButton.Create(WizardForm);
  ShareAllow.Parent := WizardForm.NextButton.Parent;
  ShareAllow.Caption := CustomMessage('ShareAllow');
  ShareAllow.Width := WizardForm.CalculateButtonWidth([ShareAllow.Caption, CustomMessage('ShareKeep')]);
  ShareAllow.Height := WizardForm.NextButton.Height;
  ShareAllow.Top := WizardForm.NextButton.Top;
  ShareAllow.Visible := False;
  ShareAllow.OnClick := @ConfirmShare;
  ShareKeep := TNewButton.Create(WizardForm);
  ShareKeep.Parent := WizardForm.NextButton.Parent;
  ShareKeep.Caption := CustomMessage('ShareKeep');
  ShareKeep.Width := ShareAllow.Width;
  ShareKeep.Height := ShareAllow.Height;
  ShareKeep.Top := ShareAllow.Top;
  ShareKeep.Visible := False;
  ShareKeep.OnClick := @ConfirmShare;
  Recognition.OnClick := @UpdateOptions;
  Details.OnClick := @UpdateOptions;
  UpdateOptions(nil);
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

procedure CurPageChanged(CurPageID: Integer);
var Gap: Integer; Policy: String;
begin
  if (CurPageID = Prefs.ID) and not WizardSilent and FreshSettings() then begin
    ShareReviewed := False;
    ShareAllowed := False;
    ShareReviewedAt := '';
    SharePageActive := True;
    SavedBackLeft := WizardForm.BackButton.Left;
    SavedNextDefault := WizardForm.NextButton.Default;
    Gap := ScaleX(6);
    ShareKeep.Left := WizardForm.NextButton.Left + WizardForm.NextButton.Width - ShareKeep.Width;
    ShareAllow.Left := ShareKeep.Left - Gap - ShareAllow.Width;
    WizardForm.BackButton.Left := ShareAllow.Left - Gap - WizardForm.BackButton.Width;
    WizardForm.NextButton.Default := False;
    WizardForm.NextButton.Visible := False;
    ShareAllow.Visible := True;
    ShareKeep.Visible := True;
    SharePolicyAvailable := False;
    if not SharePolicyBroken then begin
      SharePolicyAvailable := LoadSharePolicy(Policy);
      if not SharePolicyAvailable then PolicyFailed();
    end;
    ShareAllow.Enabled := SharePolicyAvailable;
    ShareKeep.Enabled := True;
    { No affirmative default button or implicit Enter from another field. }
    WizardForm.ActiveControl := ShareNew;
  end else if SharePageActive then begin
    SharePageActive := False;
    WizardForm.BackButton.Left := SavedBackLeft;
    WizardForm.NextButton.Default := SavedNextDefault;
    WizardForm.NextButton.Visible := True;
    ShareAllow.Visible := False;
    ShareKeep.Visible := False;
  end;
#ifdef Preview
  WizardForm.NextButton.Enabled := CurPageID <> wpReady;
#endif
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Folder: String;
begin
  Result := True;
  if (CurPageID = Prefs.ID) and not WizardSilent and FreshSettings() then begin
    Result := SharePageActive and ShareReviewed;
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

#ifndef Preview
// Uninstall only the known files in our own private directory. Never follow
// directory junctions, the game's LogsPath, or user-created backup folders.
function FileAttrs(Path: String): Cardinal;
  external 'GetFileAttributesW@kernel32.dll stdcall uninstallonly';

function LocalDirectory(const Path: String): Boolean;
begin
  Result := DirExists(Path) and ((FileAttrs(Path) and $400) = 0);
end;

procedure RemoveMatching(const Dir, Mask: String; var Failed: Boolean);
var
  Item: TFindRec;
begin
  if not LocalDirectory(Dir) then begin
    if DirExists(Dir) then Failed := True;
    Exit;
  end;
  if FindFirst(Dir + '\' + Mask, Item) then
  try
    repeat
      if (Item.Attributes and $410) = 0 then
        if not DeleteFile(Dir + '\' + Item.Name) then Failed := True;
    until not FindNext(Item);
  finally
    FindClose(Item);
  end;
end;

procedure ClearLocalJournal();
var
  Root, Images, Timing: String;
  Failed: Boolean;
  Item: TFindRec;
begin
  Root := ExpandConstant('{localappdata}\TarkovStatsApp');
  Failed := False;
  if LocalDirectory(Root) then begin
    RemoveMatching(Root, 'journal.db', Failed);
    if not Failed then begin
      RemoveMatching(Root, 'journal.db-wal', Failed);
      RemoveMatching(Root, 'journal.db-shm', Failed);
      RemoveMatching(Root, 'journal.db-journal', Failed);
    end;
    RemoveMatching(Root, 'app-auth-v2.bin', Failed);
    RemoveMatching(Root, 'ocr-layout-v1.json', Failed);
    RemoveMatching(Root, 'autoscreen.log', Failed);
    RemoveMatching(Root, 'autoscreen.previous.log', Failed);
    Images := Root + '\Autoscreen';
    RemoveMatching(Images, '*.png', Failed);
    if LocalDirectory(Images) and FindFirst(Images + '\timing-*', Item) then
    try
      repeat
        Timing := Images + '\' + Item.Name;
        if LocalDirectory(Timing) then begin
          RemoveMatching(Timing, 'frame-*.png', Failed);
          RemoveMatching(Timing, 'frames.csv', Failed);
          RemoveDir(Timing);
        end;
      until not FindNext(Item);
    finally
      FindClose(Item);
    end;
    if LocalDirectory(Images) then RemoveDir(Images);
    RemoveMatching(Root + '\Updates', 'Setup-v*.exe', Failed);
    if LocalDirectory(Root + '\Updates') then RemoveDir(Root + '\Updates');
    RemoveDir(Root);
  end else if DirExists(Root) then Failed := True;
  if RegKeyExists(HKCU, '{#SettingsKey}') then
    if not RegDeleteKeyIncludingSubkeys(HKCU, '{#SettingsKey}') then Failed := True;
  if Failed then MsgBox(CustomMessage('DataLeft'), mbError, MB_OK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  if UninstallSilent and (ExpandConstant('{param:ASKDATA|0}') <> '1') then Exit;
  if MsgBox(CustomMessage('ClearData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    ClearLocalJournal();
end;
#endif
