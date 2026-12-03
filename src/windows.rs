use std::sync::OnceLock;

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr};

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
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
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

static ENGLISH: OnceLock<bool> = OnceLock::new();

pub fn set_english(english: bool) {
    let _ = ENGLISH.set(english);
}

pub fn text<'a>(russian: &'a str, english: &'a str) -> &'a str {
    if *ENGLISH.get_or_init(|| setting_string(w!("Language")).is_some_and(|lang| lang == "en")) {
        english
    } else {
        russian
    }
}

pub fn logs_folder() -> Option<PathBuf> {
    setting_string(w!("LogsPath")).map(PathBuf::from)
}

fn setting_string(name: *const u16) -> Option<OsString> {
    let mut buffer = vec![0u16; 32768];
    let mut size = (buffer.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            name,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (result == 0 && size >= 4).then(|| OsString::from_wide(&buffer[..size as usize / 2 - 1]))
}

pub fn watch_enabled() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            w!("WatchGame"),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    result == 0 && value == 1
}

pub fn game_running() -> bool {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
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
        if String::from_utf16_lossy(name).eq_ignore_ascii_case("EscapeFromTarkov.exe") {
            return true;
        }
        found = unsafe { Process32NextW(snapshot.0, &mut process) };
    }
    false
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
