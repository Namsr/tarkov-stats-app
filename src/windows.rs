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

pub fn text<'a>(russian: &'a str, english: &'a str) -> &'a str {
    let lang = LANGUAGE.load(Ordering::Relaxed);
    let english_selected = if lang == 0 {
        let value = setting_string(w!("Language")).is_some_and(|lang| lang == "en");
        set_english(value);
        value
    } else {
        lang == 2
    };
    if english_selected { english } else { russian }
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

// The production APP endpoints are not enabled for this release. Keep the
// implementation and existing queue/credentials, but require a new explicit
// consent version before any future reactivation.
pub(crate) const APP_SERVICES_ENABLED: bool = false;

pub fn sync_enabled() -> bool {
    APP_SERVICES_ENABLED && setting_flag(w!("SyncConsentV4")).unwrap_or(false)
}

pub fn sharing_prompt_pending() -> bool {
    APP_SERVICES_ENABLED
        && (setting_flag(w!("SyncEnabled")).unwrap_or(false)
            || setting_flag(w!("SyncConsentV3")).unwrap_or(false))
        && !setting_flag(w!("SyncPromptedV4")).unwrap_or(false)
        && !sync_enabled()
}

pub fn sharing_prompt_done() {
    if APP_SERVICES_ENABLED {
        write_flag(w!("SyncPromptedV4"), true);
    }
}

pub fn save_sync(enabled: bool) -> bool {
    APP_SERVICES_ENABLED && write_flag(w!("SyncConsentV4"), enabled)
}

// GitHub update checks carry no journal data. Keep the existing choice for
// users who previously opted in, independently of the paused APP endpoint.
pub fn update_checks_enabled() -> bool {
    setting_flag(w!("SyncConsentV4"))
        .or_else(|| setting_flag(w!("SyncConsentV3")))
        .unwrap_or(false)
}

pub const RETENTION_DAYS: [u32; 4] = [3, 7, 14, 30];

pub fn cleanup_enabled() -> bool {
    setting_flag(w!("CleanupEnabled")).unwrap_or(false)
}

pub fn save_cleanup(enabled: bool) -> bool {
    write_flag(w!("CleanupEnabled"), enabled)
}

pub fn retention_days() -> u32 {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            w!("RetentionDays"),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    if status == 0 && RETENTION_DAYS.contains(&value) {
        value
    } else {
        7
    }
}

pub fn save_retention(days: u32) -> bool {
    RETENTION_DAYS.contains(&days)
        && unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                SETTINGS,
                w!("RetentionDays"),
                REG_DWORD,
                (&days as *const u32).cast(),
                4,
            ) == 0
        }
}

pub fn unchanged_log_under(
    root: &std::path::Path,
    file: &std::path::Path,
    modified: std::time::SystemTime,
    length: u64,
) -> bool {
    use std::{fs, os::windows::fs::MetadataExt};
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let Some(parent) = file.parent() else {
        return false;
    };
    fs::symlink_metadata(parent)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        && fs::symlink_metadata(file).is_ok_and(|m| {
            m.is_file()
                && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && m.modified().is_ok_and(|time| time == modified)
                && m.len() == length
        })
        && file
            .canonicalize()
            .is_ok_and(|path| path.parent().and_then(std::path::Path::parent) == Some(root))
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
    write_flag(w!("Borderless"), v)
}
pub fn capture_enabled() -> bool {
    ocr_enabled() || combat_enabled()
}
pub fn request_borderless() -> bool {
    use winrt::{
        Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind},
        Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus,
        Win32::System::WinRT::*,
    };
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return false;
        }
        let granted =
            GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
                .and_then(|op| op.join())
                .is_ok_and(|status| status == AppCapabilityAccessStatus::Allowed);
        RoUninitialize();
        granted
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
