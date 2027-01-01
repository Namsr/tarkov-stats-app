use std::sync::atomic::{AtomicU8, Ordering};

use std::{
    ffi::OsString,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::PathBuf,
    process::Command,
    ptr,
};

use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Registry::{
                HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
                RegGetValueW, RegSetKeyValueW,
            },
            Threading::CreateMutexW,
        },
    },
    w,
};

const SETTINGS: *const u16 = w!("Software\\TarkovStatsApp");

pub struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn instance(demo: bool) -> Result<Option<Handle>, &'static str> {
    let name = if demo {
        w!("Local\\TarkovStatsDemo")
    } else {
        w!("Local\\TarkovStatsApp")
    };
    let mutex = unsafe { CreateMutexW(ptr::null(), 0, name) };
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if mutex.is_null() {
        return Err(text(
            "Не удалось запустить Tarkov Stats.",
            "Could not start Tarkov Stats.",
        ));
    }
    let handle = Handle(mutex);
    Ok((!exists).then_some(handle))
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_english(english: bool) {
    LANGUAGE.store(if english { 2 } else { 1 }, Ordering::Relaxed);
}

fn english_selected() -> bool {
    let lang = LANGUAGE.load(Ordering::Relaxed);
    if lang == 0 {
        let value =
            setting_string(w!("Language")).map_or_else(|| !russian_ui(), |lang| lang == "en");
        set_english(value);
        value
    } else {
        lang == 2
    }
}

pub fn text<'a>(russian: &'a str, english: &'a str) -> &'a str {
    if english_selected() { english } else { russian }
}

fn russian_ui() -> bool {
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x19 }
}

pub fn dialog_language() -> u16 {
    if english_selected() { 0x0409 } else { 0x0419 }
}

pub fn logs_folder() -> Option<PathBuf> {
    setting_string(w!("LogsPath")).map(PathBuf::from)
}

fn setting_string(name: *const u16) -> Option<OsString> {
    registry_string(SETTINGS, name)
}

fn registry_string(key: *const u16, name: *const u16) -> Option<OsString> {
    let mut buffer = vec![0u16; 32768];
    let mut size = (buffer.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (result == 0 && size >= 4).then(|| OsString::from_wide(&buffer[..size as usize / 2 - 1]))
}

fn setting_flag(name: *const u16) -> Option<bool> {
    read_number(name).map(|v| v == 1)
}
fn read_number(name: *const u16) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            name,
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(value)
}

fn write_flag(name: *const u16, checked: bool) -> bool {
    write_number(name, u32::from(checked))
}
fn write_number(name: *const u16, value: u32) -> bool {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            name,
            REG_DWORD,
            (&value as *const u32).cast(),
            4,
        ) == 0
    }
}

pub fn season_start() -> Option<chrono::NaiveDate> {
    let n = read_number(w!("SeasonStart"))?;
    chrono::NaiveDate::from_ymd_opt((n / 10000) as i32, n / 100 % 100, n % 100)
        .filter(|d| *d >= chrono::NaiveDate::from_ymd_opt(2016, 1, 1).unwrap())
}
pub fn save_season_start(d: chrono::NaiveDate) -> bool {
    use chrono::Datelike;
    write_number(
        w!("SeasonStart"),
        d.year() as u32 * 10000 + d.month() * 100 + d.day(),
    )
}

pub fn watch_preference() -> Option<bool> {
    setting_flag(w!("WatchGame"))
}

// Account login and online comparisons are not part of this upload-only candidate.
pub(crate) const APP_SERVICES_ENABLED: bool = false;

// Independent from sharing consent. Missing preference means check at startup.
pub fn automatic_updates() -> bool {
    automatic_updates_value(setting_flag(w!("AutoUpdateChecks")))
}

pub(crate) fn automatic_updates_value(saved: Option<bool>) -> bool {
    saved.unwrap_or(true)
}

pub fn save_automatic_updates(enabled: bool) -> bool {
    write_flag(w!("AutoUpdateChecks"), enabled)
}

// A single record prevents a stale grant from being paired with a newer cutoff
// (or a refused Setup choice) if installation is interrupted between writes.
const SHARE_DECISION: *const u16 = w!("AggregateExchangeV7");
#[derive(Debug, PartialEq, Eq)]
pub enum ShareDecision {
    Local,
    Active,
    SetupLocal,
    SetupNew(String),
}
fn parse_share_decision(raw: Option<&str>) -> ShareDecision {
    match raw {
        Some("on") => ShareDecision::Active,
        Some("decline") => ShareDecision::SetupLocal,
        Some(v) if v.starts_with("accept:") => {
            let at = &v[7..];
            // Accept only the exact UTC millisecond form emitted by interactive Setup.
            if let Ok(t) = chrono::DateTime::parse_from_rfc3339(at)
                && t.timestamp_millis() > 0
                && t.with_timezone(&chrono::Utc)
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    == at
            {
                ShareDecision::SetupNew(at.to_string())
            } else {
                ShareDecision::Local
            }
        }
        _ => ShareDecision::Local,
    }
}
pub fn share_decision() -> ShareDecision {
    let v = setting_string(SHARE_DECISION).and_then(|v| v.into_string().ok());
    parse_share_decision(v.as_deref())
}
pub fn sync_enabled() -> bool {
    share_decision() == ShareDecision::Active
}
pub fn save_sync(enabled: bool) -> bool {
    let (ptr, bytes) = if enabled {
        (w!("on"), 6)
    } else {
        (w!("off"), 8)
    };
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            SHARE_DECISION,
            REG_SZ,
            ptr.cast(),
            bytes,
        ) == 0
    }
}
#[cfg(test)]
#[test]
fn setup_decision_is_atomic_and_legacy_preferences_do_not_authorize() {
    for v in [
        None,
        Some("1"),
        Some("true"),
        Some(""),
        Some("accept:"),
        Some("accept:invalid"),
        Some("accept:2026-99-42T10:00:00.000Z"),
        Some("off"),
    ] {
        assert_eq!(parse_share_decision(v), ShareDecision::Local);
    }
    assert_eq!(
        parse_share_decision(Some("decline")),
        ShareDecision::SetupLocal
    );
    assert_eq!(
        parse_share_decision(Some("accept:2026-01-03T02:05:00.001Z")),
        ShareDecision::SetupNew("2026-01-03T02:05:00.001Z".into())
    );
}
pub fn save_language(english: bool) -> bool {
    let lang = if english { w!("en") } else { w!("ru") };
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            w!("Language"),
            REG_SZ,
            lang.cast(),
            6,
        ) == 0
    }
}

pub fn save_autostart(enabled: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut command = OsString::from("\"");
    command.push(exe);
    command.push("\" --watch-game");
    let value: Vec<_> = command.encode_wide().chain([0]).collect();
    let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    unsafe {
        if enabled
            && RegSetKeyValueW(
                HKEY_CURRENT_USER,
                run,
                w!("TarkovStatsApp"),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            ) != 0
        {
            return false;
        }
        if !write_flag(w!("WatchGame"), enabled) {
            return false;
        }
        if !enabled {
            windows_sys::Win32::System::Registry::RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                run,
                w!("TarkovStatsApp"),
            );
        }
    }
    true
}

pub fn uninstaller() -> Option<PathBuf> {
    let installed = registry_string(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TarkovStatsApp_is1"),
        w!("UninstallString"),
    )?;
    let command = installed.to_str()?;
    let path = PathBuf::from(command.strip_prefix('"')?.strip_suffix('"')?);
    let name = path.file_name()?.to_str()?;
    let number = name.strip_prefix("unins")?.strip_suffix(".exe")?;
    if number.len() != 3 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let canonical = path.canonicalize().ok()?;
    (canonical.parent() == exe.parent() && path.is_file() && path.with_extension("dat").is_file())
        .then_some(path)
}

pub fn start_uninstaller(path: PathBuf) -> bool {
    let Some(system) = std::env::var_os("SystemRoot").map(PathBuf::from) else {
        return false;
    };
    Command::new(system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
            "Wait-Process -Id ([int]$env:TARKOV_STATS_EXIT_PID) -ErrorAction SilentlyContinue; Start-Process -FilePath $env:TARKOV_STATS_UNINSTALLER -ArgumentList '/SILENT','/ASKDATA=1','/NORESTART'"])
        .env("TARKOV_STATS_EXIT_PID", std::process::id().to_string())
        .env("TARKOV_STATS_UNINSTALLER", path)
        .env_remove(crate::TOKEN_ENV)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .is_ok()
}

pub fn ocr_enabled() -> bool {
    setting_flag(w!("RaidOCR")).unwrap_or(false)
}
pub fn save_ocr(value: bool) -> bool {
    write_flag(w!("RaidOCR"), value)
}
pub fn game_running() -> bool {
    game_process(None)
}
pub fn game_process(pid: Option<u32>) -> bool {
    game_pid(pid).is_some()
}
pub fn game_pid(pid: Option<u32>) -> Option<u32> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let snapshot = Handle(snapshot);
    let mut process = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = unsafe { Process32FirstW(snapshot.0, &mut process) };
    while found != 0 {
        let name = process
            .szExeFile
            .split(|&c| c == 0)
            .next()
            .unwrap_or_default();
        if pid.is_none_or(|id| id == process.th32ProcessID)
            && String::from_utf16_lossy(name).eq_ignore_ascii_case("EscapeFromTarkov.exe")
        {
            return Some(process.th32ProcessID);
        }
        found = unsafe { Process32NextW(snapshot.0, &mut process) };
    }
    None
}

#[cfg(not(debug_assertions))]
pub fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            message.as_ptr(),
            w!("Tarkov Stats"),
            MB_ICONERROR,
        )
    };
}

pub fn combat_enabled() -> bool {
    setting_flag(w!("CombatOCR")).unwrap_or(false)
}
// Per-user test switch. Never enabled by the installer or telemetry consent.
pub fn save_raid_screens() -> bool {
    setting_flag(w!("SaveRaidScreens")).unwrap_or(false)
        && combat_details_enabled()
        && combat_enabled()
}
pub fn combat_details_enabled() -> bool {
    // Older versions saved details whenever combat recognition was on.
    setting_flag(w!("CombatDetails")).unwrap_or(true)
}
pub fn save_combat(v: bool) -> bool {
    write_flag(w!("CombatOCR"), v)
}
pub fn background_enabled() -> bool {
    setting_flag(w!("BackgroundOCR")).unwrap_or(false)
}
pub fn save_background(v: bool) -> bool {
    write_flag(w!("BackgroundOCR"), v)
}
pub fn borderless() -> bool {
    setting_flag(w!("Borderless")).unwrap_or(false)
}
pub fn save_borderless(v: bool) -> bool {
    let saved = write_flag(w!("Borderless"), v);
    if saved {
        mark_border_choice();
    }
    saved
}
pub fn capture_enabled() -> bool {
    ocr_enabled() || combat_enabled()
}
fn should_offer_borderless(capture: bool, enabled: bool, asked: bool) -> bool {
    capture && !enabled && !asked
}

fn mark_border_choice() {
    write_flag(w!("BorderPromptV1"), true);
}

pub fn border_offer_needed() -> bool {
    should_offer_borderless(
        capture_enabled(),
        borderless(),
        setting_flag(w!("BorderPromptV1")) == Some(true),
    )
}

pub fn offer_borderless(owner: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
    if !border_offer_needed() {
        return;
    }
    match handle_border_access(owner, border_access(), true) {
        Some(true) => {
            if !save_borderless(true) {
                crate::desktop::show_border_message(
                    owner,
                    text("Не удалось сохранить настройку", "Could not save setting"),
                    MB_ICONERROR,
                );
            }
        }
        Some(false) => mark_border_choice(),
        // An unavailable API is not a user decision. A future launch may try again.
        None => {}
    }
}

// Windows need not prompt again if desktop capture is already allowed.
fn confirm_borderless(owner: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let message = text(
        "Скрыть жёлтую рамку при захвате окна Tarkov после рейда?\n\nЕсли выбрать «Нет», распознавание продолжит работать с рамкой. Выбор можно изменить в настройках Tarkov Stats.",
        "Hide the yellow border when capturing the Tarkov window after raids?\n\nIf you choose No, recognition will continue with the border visible. You can change this in Tarkov Stats settings.",
    );
    let answer = crate::desktop::show_border_message(
        owner,
        message,
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
    );
    answer == IDYES
}

#[derive(Debug, PartialEq, Eq)]
enum BorderAccess {
    AlreadyAllowed,
    Granted,
    Declined,
    NeedsSettings,
    DeniedBySystem,
    NotDeclaredByApp,
    Unsupported,
    Unavailable,
}

use winrt::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus as Access;

fn resolve_border_access(
    current: Option<Access>,
    request: impl FnOnce() -> Option<Access>,
) -> BorderAccess {
    // A definitive denial is not a pending consent prompt. In particular,
    // settings cannot supply a missing package capability or override policy.
    match current {
        Some(Access::DeniedByUser) => return BorderAccess::NeedsSettings,
        Some(Access::DeniedBySystem) => return BorderAccess::DeniedBySystem,
        Some(Access::NotDeclaredByApp) => return BorderAccess::NotDeclaredByApp,
        _ => {}
    }
    // The documented borderless capability requires RequestAccessAsync.
    // Even an allowed preflight must not replace the actual request result.
    match request() {
        Some(Access::Allowed) if current == Some(Access::Allowed) => BorderAccess::AlreadyAllowed,
        Some(Access::Allowed) => BorderAccess::Granted,
        // A refusal after a request might be a fresh decision; do not nag by
        // immediately telling the user to reverse it in Settings.
        Some(Access::DeniedByUser) => BorderAccess::Declined,
        Some(Access::DeniedBySystem) => BorderAccess::DeniedBySystem,
        Some(Access::NotDeclaredByApp) => BorderAccess::NotDeclaredByApp,
        _ => BorderAccess::Unavailable,
    }
}

fn border_access() -> BorderAccess {
    use winrt::{
        Foundation::Metadata::ApiInformation,
        Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind},
        Security::Authorization::AppCapabilityAccess::AppCapability,
        Win32::System::WinRT::*,
        core::h,
    };
    unsafe {
        // A native UI thread may already have a different COM apartment.
        // Balance a successful initialization, and do not call WinRT if both
        // initialization modes failed.
        if RoInitialize(RO_INIT_MULTITHREADED)
            .or_else(|_| RoInitialize(RO_INIT_SINGLETHREADED))
            .is_err()
        {
            return BorderAccess::Unavailable;
        }
        let result = match ApiInformation::IsTypePresent(h!(
            "Windows.Graphics.Capture.GraphicsCaptureAccess"
        )) {
            Ok(false) => BorderAccess::Unsupported,
            Err(_) => BorderAccess::Unavailable,
            Ok(true) => {
                let current = AppCapability::Create(h!("graphicsCaptureWithoutBorder"))
                    .and_then(|cap| cap.CheckAccess())
                    .ok();
                resolve_border_access(current, || {
                    GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
                        .and_then(|op| op.join())
                        .ok()
                })
            }
        };
        RoUninitialize();
        result
    }
}

// Some(false) means the permission is currently unavailable by a definitive
// decision; None means the request failed without establishing a decision.
fn handle_border_access(
    owner: windows_sys::Win32::Foundation::HWND,
    access: BorderAccess,
    automatic: bool,
) -> Option<bool> {
    match access {
        BorderAccess::AlreadyAllowed if automatic => Some(confirm_borderless(owner)),
        BorderAccess::AlreadyAllowed | BorderAccess::Granted => Some(true),
        BorderAccess::Declined => Some(false),
        BorderAccess::NeedsSettings => retry_borderless(owner),
        BorderAccess::Unavailable => {
            if !automatic {
                explain_border_access(owner, access);
            }
            None
        }
        _ => {
            if !automatic || access != BorderAccess::Unsupported {
                explain_border_access(owner, access);
            }
            Some(false)
        }
    }
}

pub fn request_borderless(owner: windows_sys::Win32::Foundation::HWND) -> bool {
    let decision = handle_border_access(owner, border_access(), false);
    if decision == Some(false) {
        mark_border_choice();
    }
    decision == Some(true)
}

fn explain_border_access(owner: windows_sys::Win32::Foundation::HWND, access: BorderAccess) {
    use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
    let message = match access {
        BorderAccess::DeniedBySystem => text(
            "Windows запрещает скрытие рамки на этом устройстве. Приложение не может отменить системный запрет. Распознавание продолжит работать с рамкой.",
            "Windows blocks borderless capture on this device. The app cannot override the system restriction. Recognition continues with the border visible.",
        ),
        BorderAccess::NotDeclaredByApp => text(
            "Этой версии Tarkov Stats недоступно разрешение Windows на скрытие рамки. Ничего дополнительно скачивать не нужно. Распознавание продолжит работать с рамкой.",
            "This version of Tarkov Stats cannot obtain Windows permission to hide the border. No extra download is needed. Recognition continues with the border visible.",
        ),
        BorderAccess::Unsupported => text(
            "Эта версия Windows не поддерживает скрытие рамки. Распознавание может работать с рамкой.",
            "This Windows version does not support hiding the border. Recognition can still run with the border.",
        ),
        BorderAccess::Unavailable => text(
            "Не удалось проверить разрешение на скрытие рамки. Распознавание продолжит работать с рамкой. Позже можно повторить проверку в настройках Tarkov Stats.",
            "Could not check permission to hide the border. Recognition continues with the border visible. You can retry later in Tarkov Stats settings.",
        ),
        BorderAccess::NeedsSettings => text(
            "Разрешение Windows не изменилось. Распознавание продолжит работать с рамкой. Можно повторить проверку в настройках Tarkov Stats.",
            "Windows permission has not changed. Recognition continues with the border visible. You can retry in Tarkov Stats settings.",
        ),
        _ => return,
    };
    crate::desktop::show_border_message(owner, message, MB_ICONINFORMATION);
}

fn retry_borderless(owner: windows_sys::Win32::Foundation::HWND) -> Option<bool> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::*};
    let msg = text(
        "Windows не разрешает скрыть жёлтую рамку. Открыть параметры Windows?\n\nЧтобы скрыть рамку в Tarkov Stats, разрешите приложениям отключать границу снимка экрана. Это разрешение может затронуть и другие приложения.\n\nЕсли выбрать «Нет», распознавание продолжит работать с рамкой.",
        "Windows is blocking borderless capture. Open Windows settings?\n\nTo hide the border in Tarkov Stats, allow apps to turn off the screenshot border. This permission may also affect other apps.\n\nChoose No to keep recognition running with the border.",
    );
    if crate::desktop::show_border_message(
        owner,
        msg,
        MB_ICONINFORMATION | MB_YESNO | MB_DEFBUTTON2,
    ) != IDYES
    {
        return Some(false);
    }
    let opened = unsafe {
        ShellExecuteW(
            owner,
            w!("open"),
            w!("ms-settings:privacy-graphicscapturewithoutborder"),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    };
    let prompt = if opened {
        text(
            "После изменения параметров Windows нажмите «Повтор», чтобы проверить доступ и скрыть рамку в Tarkov Stats.",
            "After changing Windows settings, select Retry to check access and hide the border in Tarkov Stats.",
        )
    } else {
        text(
            "Не удалось открыть параметры Windows. Проверьте раздел «Конфиденциальность и безопасность» → «Границы снимков экрана» и нажмите «Повтор».",
            "Could not open Windows settings. Check Privacy & security → Screenshot borders, then select Retry.",
        )
    };
    if crate::desktop::show_border_message(owner, prompt, MB_RETRYCANCEL | MB_ICONINFORMATION)
        != IDRETRY
    {
        return Some(false);
    }
    // A single recheck is enough; policy/manifest failures must not loop back to Settings.
    let access = border_access();
    match access {
        BorderAccess::AlreadyAllowed | BorderAccess::Granted => Some(true),
        BorderAccess::Declined => Some(false),
        BorderAccess::Unavailable => {
            explain_border_access(owner, access);
            None
        }
        _ => {
            explain_border_access(owner, access);
            Some(false)
        }
    }
}

#[test]
fn border_access_respects_windows_decisions() {
    for (status, expected) in [
        (Access::DeniedByUser, BorderAccess::NeedsSettings),
        (Access::DeniedBySystem, BorderAccess::DeniedBySystem),
        (Access::NotDeclaredByApp, BorderAccess::NotDeclaredByApp),
    ] {
        assert_eq!(
            resolve_border_access(Some(status), || panic!("must not request again")),
            expected
        );
    }
    // A positive/unknown preflight still requires the native request; a
    // refusal must never immediately present a second request to reverse it.
    for current in [
        None,
        Some(Access::UserPromptRequired),
        Some(Access::Allowed),
    ] {
        let granted = if current == Some(Access::Allowed) {
            BorderAccess::AlreadyAllowed
        } else {
            BorderAccess::Granted
        };
        for (result, expected) in [
            (Some(Access::Allowed), granted),
            (Some(Access::DeniedByUser), BorderAccess::Declined),
            (Some(Access::DeniedBySystem), BorderAccess::DeniedBySystem),
            (
                Some(Access::NotDeclaredByApp),
                BorderAccess::NotDeclaredByApp,
            ),
            (Some(Access::UserPromptRequired), BorderAccess::Unavailable),
            (None, BorderAccess::Unavailable),
        ] {
            assert_eq!(resolve_border_access(current, || result), expected);
        }
    }
}

#[test]
fn border_prompt_requires_capture_without_previous_choice() {
    for capture in [false, true] {
        for enabled in [false, true] {
            for asked in [false, true] {
                assert_eq!(
                    should_offer_borderless(capture, enabled, asked),
                    (capture, enabled, asked) == (true, false, false)
                );
            }
        }
    }
}

pub fn close_to_tray() -> bool {
    setting_flag(w!("CloseToTray")).unwrap_or(true)
}
pub fn save_close_to_tray(v: bool) -> bool {
    write_flag(w!("CloseToTray"), v)
}
pub fn notify_enabled() -> bool {
    setting_flag(w!("NotifySaved")).unwrap_or(false)
}
pub fn save_notify(v: bool) -> bool {
    write_flag(w!("NotifySaved"), v)
}
pub fn notify_volume() -> u32 {
    read_number(w!("NotifyVolume"))
        .filter(|v| (5..=100).contains(v))
        .unwrap_or(15)
}
pub fn save_volume(v: u32) -> bool {
    (5..=100).contains(&v) && write_number(w!("NotifyVolume"), v)
}

pub fn journal_filters() -> (usize, usize) {
    (
        read_number(w!("JournalRole"))
            .filter(|v| *v <= 2)
            .unwrap_or(0) as usize,
        read_number(w!("JournalMode"))
            .filter(|v| *v <= 4)
            .unwrap_or(0) as usize,
    )
}
pub fn save_journal_filters(role: usize, mode: usize) {
    write_number(w!("JournalRole"), role as u32);
    write_number(w!("JournalMode"), mode as u32);
}
