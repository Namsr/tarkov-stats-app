#![windows_subsystem = "windows"]
#![cfg(all(windows, not(test)))]

// Local, interactive test. Only the STATIC window created here is captured.
use std::{
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
    w,
};
use winrt::{
    Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind},
    Security::Authorization::AppCapabilityAccess::{
        AppCapability, AppCapabilityAccessStatus as Access,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::h,
};

#[path = "../src/outcomes/wgc.rs"]
mod wgc;
static ALLOW: AtomicBool = AtomicBool::new(false);
static APPLIED: AtomicBool = AtomicBool::new(false);
mod windows {
    pub fn borderless() -> bool {
        super::ALLOW.load(super::Ordering::Relaxed)
    }
}
fn diagnostic(event: std::fmt::Arguments<'_>) {
    APPLIED.store(
        event.to_string() == "borderless_applied=true",
        Ordering::Relaxed,
    );
}
fn russian() -> bool {
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x19 }
}
fn text<'a>(ru: &'a str, en: &'a str) -> &'a str {
    if russian() { ru } else { en }
}
fn status(value: &winrt::core::Result<Access>) -> String {
    match value {
        Ok(v) => match *v {
            Access::Allowed => text("разрешено", "allowed"),
            Access::DeniedBySystem => text("запрещено системой", "blocked by the system"),
            Access::DeniedByUser => text("отказ пользователя", "denied by user"),
            Access::UserPromptRequired => text("требуется согласие", "user consent required"),
            Access::NotDeclaredByApp => {
                text("нет разрешения в манифесте", "not declared in manifest")
            }
            _ => text("неизвестно", "unknown"),
        }
        .into(),
        Err(e) => format!("{} 0x{:08X}", text("ошибка", "error"), e.code().0),
    }
}
fn check() -> winrt::core::Result<Access> {
    AppCapability::Create(h!("graphicsCaptureWithoutBorder"))?.CheckAccess()
}
fn dialog(msg: &str, flags: MESSAGEBOX_STYLE) -> i32 {
    let wide: Vec<_> = msg.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide.as_ptr(),
            if russian() {
                w!("Tarkov Stats — проверка рамки")
            } else {
                w!("Tarkov Stats — border check")
            },
            flags,
        )
    }
}
fn sample(hwnd: HWND) -> winrt::core::Result<bool> {
    let mut cap = wgc::Capture::open(hwnd)?;
    assert_eq!(cap.window, hwnd);
    let mut received = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            if IsWindow(hwnd) == 0 {
                break;
            }
        }
        if !received {
            received = cap.next(|_, _| ())?.is_some();
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(received)
}
fn main() {
    unsafe {
        if let Err(err) = RoInitialize(RO_INIT_MULTITHREADED) {
            dialog(&format!("WinRT: 0x{:08X}", err.code().0), MB_ICONERROR);
            return;
        }
    }
    let before = check();
    let arg = std::env::args().nth(1);
    let test = matches!(arg.as_deref(), Some("--local-qa" | "--denied-qa"));
    if arg.as_deref() == Some("--denied-qa") && matches!(before, Ok(Access::Allowed)) {
        println!("Access is still Allowed");
        return;
    }
    if arg.as_deref() == Some("--local-qa") && !matches!(before, Ok(Access::Allowed)) {
        return;
    }
    if !test
        && dialog(
            &format!(
                "{} — {}.\n\n{}",
                text("Доступ до проверки", "Current access"),
                status(&before),
                text(
                    "Запросить у Windows захват без рамки и проверить его на тестовом окне в течение 5 секунд?\n\nОбратите внимание, будет ли вокруг него жёлтая рамка. Игра и рабочий стол не захватываются. Снимки не сохраняются.",
                    "Ask Windows for borderless capture and test it on a sample window for 5 seconds?\n\nWatch for a yellow border. Only the test window is captured. No images are saved."
                )
            ),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION,
        ) != IDYES
    {
        return;
    }
    let result = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
        .and_then(|op| op.join());
    let after = check();
    let allowed = matches!(result, Ok(Access::Allowed))
        || (matches!(before, Ok(Access::Allowed))
            && matches!(after, Ok(Access::Allowed))
            && result.is_err());
    ALLOW.store(allowed, Ordering::Relaxed);
    let hwnd = unsafe {
        let width = 600.min(GetSystemMetrics(SM_CXSCREEN) - 40);
        let height = 320.min(GetSystemMetrics(SM_CYSCREEN) - 40);
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            if russian() {
                w!("Tarkov Stats    •    Проверка жёлтой рамки    •    5 секунд")
            } else {
                w!("Tarkov Stats    •    Yellow border check    •    5 seconds")
            },
            WS_POPUP | WS_VISIBLE | 0x201,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        dialog(
            text(
                "Не удалось создать тестовое окно.",
                "Could not create the test window.",
            ),
            MB_ICONERROR,
        );
        return;
    }
    let frame = match sample(hwnd) {
        Ok(true) => text("кадр получен", "frame received").into(),
        Ok(false) => text("нет кадра", "no frame").into(),
        Err(e) => format!("{} 0x{:08X}", text("ошибка", "error"), e.code().0),
    };
    unsafe {
        DestroyWindow(hwnd);
    }
    wgc::finish_apartment(Some(Instant::now()));
    let setting = if !allowed {
        text("не запрашивался", "not requested")
    } else if APPLIED.load(Ordering::Relaxed) {
        text("принят API", "accepted by the API")
    } else {
        text("не применён", "not applied")
    };
    let report = format!(
        "{} — {}\n{} — {}\n{} — {}\n{} — {frame}\n{} — {setting}\n\n{}",
        text("До запроса", "Before request"),
        status(&before),
        text("Ответ Windows", "Windows response"),
        status(&result),
        text("После запроса", "After request"),
        status(&after),
        text("Захват", "Capture"),
        text("Режим без рамки", "Borderless mode"),
        text(
            "Сообщите, был ли системный запрос и видели ли вы рамку.",
            "Please report whether you saw a Windows permission prompt and a yellow border."
        )
    );
    if test {
        println!("{report}");
    } else {
        dialog(&report, MB_ICONINFORMATION);
    }
}
