use super::*;
use std::time::Instant;
use windows_sys::Win32::{
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
    UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    },
};
const CALLBACK: u32 = WM_APP + 20;
pub(super) const CHANGED: u32 = WM_APP + 21;
struct Tray {
    data: NOTIFYICONDATAW,
    created: u32,
    registered: bool,
    last: Option<(Instant, u64)>,
    cores: f64,
    usage: String,
}
thread_local! { static ICON:RefCell<Option<Tray>>=const{RefCell::new(None)}; }
fn process_usage() -> Option<(u64, usize)> {
    unsafe {
        let process = GetCurrentProcess();
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        let (mut a, mut b, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        if GetProcessTimes(process, &mut a, &mut b, &mut kernel, &mut user) == 0
            || K32GetProcessMemoryInfo(process, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32)
                == 0
        {
            return None;
        }
        let ticks = |x: FILETIME| ((x.dwHighDateTime as u64) << 32) + x.dwLowDateTime as u64;
        Some((ticks(kernel) + ticks(user), m.WorkingSetSize))
    }
}
fn state() -> &'static str {
    use crate::outcomes::Activity::*;
    match crate::outcomes::activity() {
        Capturing if crate::outcomes::sheet::enabled() => {
            text("Идёт запись кадров", "Saving diagnostic frames")
        }
        Capturing => text("Идёт распознавание", "Reading game window"),
        Paused => text("Захват на паузе", "Capture paused"),
        Failed => text("Ошибка захвата", "Capture error"),
        Idle if !crate::windows::capture_enabled() => text("Захват выключен", "Capture disabled"),
        Idle => text("Запись не идёт · ожидание", "Not recording · waiting"),
    }
}
impl Tray {
    fn update(&mut self) {
        self.usage = if text("ru", "en") == "ru" {
            self.usage.replace("MiB", "МиБ").replace('.', ",")
        } else {
            self.usage.replace("МиБ", "MiB").replace(',', ".")
        };
        if let Some((ticks, bytes)) = process_usage() {
            let now = Instant::now();
            let cpu = match self.last {
                Some((prev, old)) if now.duration_since(prev).as_secs_f64() >= 0.5 => {
                    let percent = (ticks.saturating_sub(old) as f64 / 100000.)
                        / now.duration_since(prev).as_secs_f64()
                        / self.cores;
                    self.last = Some((now, ticks));
                    Some(format!("{percent:.2}%"))
                }
                None => {
                    self.last = Some((now, ticks));
                    Some("…".into())
                }
                _ => None,
            };
            if let Some(cpu) = cpu {
                self.usage = format!(
                    "CPU {cpu}   ·   RAM {:.1} {}",
                    bytes as f64 / 1048576.,
                    text("МиБ", "MiB")
                )
            }
        }
        if text("ru", "en") == "ru" {
            self.usage = self.usage.replace('.', ",");
        }
        let tip = format!(
            "Tarkov Stats\n{}\n{}",
            state(),
            self.usage.replace("   ·   ", "\n")
        );
        let mut buf = [0u16; 128];
        for (c, v) in buf.iter_mut().take(127).zip(tip.encode_utf16()) {
            *c = v
        }
        if self.registered && self.data.szTip == buf {
            return;
        }
        self.data.szTip = buf;
        unsafe {
            if self.registered {
                self.data.uFlags = NIF_TIP;
                self.registered = Shell_NotifyIconW(NIM_MODIFY, &self.data) != 0;
            }
            if !self.registered {
                self.data.uFlags = NIF_TIP | NIF_ICON | NIF_MESSAGE;
                self.registered = Shell_NotifyIconW(NIM_ADD, &self.data) != 0;
            }
        }
    }
}
pub(super) fn install(window: HWND, icon: HICON) {
    let mut t = Tray {
        data: NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            hIcon: icon,
            uCallbackMessage: CALLBACK,
            ..Default::default()
        },
        created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        registered: false,
        last: None,
        usage: String::new(),
        cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f64,
    };
    t.update();
    ICON.with_borrow_mut(|s| *s = Some(t));
}
pub(super) fn handle(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if msg == WM_DESTROY {
        if let Some(t) = ICON.take() {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &t.data);
            }
        }
        return false;
    }
    if msg == CHANGED || (msg == WM_TIMER && wp == 1) || msg >= 0xc000 {
        ICON.with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut()
                && let Some(t) = slot.as_mut()
            {
                if msg == t.created {
                    t.registered = false
                }
                if msg == t.created || msg == WM_TIMER || msg == CHANGED {
                    t.update()
                }
            }
        });
        return msg == CHANGED;
    }
    if msg != CALLBACK || wp != 1 {
        return false;
    }
    if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(window) } == 0 {
        return true;
    }
    unsafe {
        if lp as u32 == WM_LBUTTONUP {
            PostMessageW(window, SHOW_JOURNAL, 0, 0);
        }
        if lp as u32 == WM_RBUTTONUP {
            popup(window);
        }
    }
    true
}
// Keep native menu keyboard handling, accessible strings and screen-edge placement.
const FIRST: u32 = 0x5a10;
const MENU_WIDTH: i32 = 234;
const HEIGHTS: [i32; 8] = [34, 24, 23, 23, 9, 30, 30, 32];
fn label(row: usize) -> &'static str {
    match row {
        0 => "Tarkov Stats",
        1 => state(),
        2 => text("Процессор", "Processor"),
        3 => text("Память", "Memory"),
        5 => text("Открыть журнал", "Open journal"),
        6 => text("Скрыть в трей", "Hide to tray"),
        7 => text("Завершить работу", "Quit Tarkov Stats"),
        _ => "",
    }
}
fn paint_row(
    dc: HDC,
    r: RECT,
    row: usize,
    selected: bool,
    disabled: bool,
    icon: HICON,
    metrics: &str,
    scale: i32,
) {
    let u = |v: i32| (v * scale + 48) / 96;
    let active = selected && !disabled;
    let surface = if active { 0x292929 } else { 0x151515 };
    let fg = if disabled {
        0x858585
    } else if row == 7 {
        0x8989ff
    } else {
        TEXT
    };
    let muted = 0xababab;
    unsafe {
        let saved = SaveDC(dc);
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, surface);
        FillRect(dc, &r, brush);
        let mid = (r.top + r.bottom) / 2;
        let x = r.left + u(12);
        let right = r.right - u(12);
        let put = |value: &str,
                   left: i32,
                   size: i32,
                   weight: i32,
                   color: u32,
                   symbol: bool,
                   align: u32| {
            let f = CreateFontW(
                -u(size),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                if symbol {
                    w!("Segoe MDL2 Assets")
                } else {
                    w!("Segoe UI")
                },
            );
            let prev = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, color);
            let mut bounds = RECT { left, right, ..r };
            DrawTextW(
                dc,
                wide(value).as_ptr(),
                -1,
                &mut bounds,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
            );
            SelectObject(dc, prev);
            DeleteObject(f);
        };
        match row {
            0 => {
                DrawIconEx(
                    dc,
                    x - u(2),
                    mid - u(10),
                    icon,
                    u(20),
                    u(20),
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
                put(label(0), x + u(26), 15, 650, TEXT, false, DT_LEFT);
            }
            1 => {
                let color = match crate::outcomes::activity() {
                    crate::outcomes::Activity::Capturing => GREEN,
                    crate::outcomes::Activity::Failed => RED,
                    crate::outcomes::Activity::Paused => 0x55bbff,
                    _ => muted,
                };
                SetDCBrushColor(dc, color);
                SelectObject(dc, brush);
                SelectObject(dc, GetStockObject(NULL_PEN));
                Ellipse(dc, x + u(4), mid - u(4), x + u(13), mid + u(5));
                put(label(1), x + u(26), 13, 500, color, false, DT_LEFT);
            }
            4 => {
                SetDCBrushColor(dc, 0x353535);
                FillRect(
                    dc,
                    &RECT {
                        left: x,
                        top: mid,
                        right,
                        bottom: mid + u(1),
                    },
                    brush,
                );
            }
            _ => {
                let glyph = match row {
                    2 => "\u{e9d9}",
                    3 => "\u{eda2}",
                    5 => "\u{e8fd}",
                    6 => "\u{e921}",
                    _ => "\u{e7e8}",
                };
                let tint = if row == 7 || active { fg } else { muted };
                put(glyph, x, 14, 400, tint, true, DT_LEFT);
                put(
                    label(row),
                    x + u(26),
                    13,
                    400,
                    if row < 4 { muted } else { fg },
                    false,
                    DT_LEFT,
                );
                if row == 2 || row == 3 {
                    let value = metrics
                        .split("   ·   ")
                        .nth(row - 2)
                        .and_then(|v| v.split_once(' '))
                        .map(|(_, n)| n)
                        .unwrap_or("…");
                    put(value, x, 13, 600, TEXT, false, DT_RIGHT);
                }
            }
        }
        RestoreDC(dc, saved);
    }
}
pub(super) fn menu_draw(msg: u32, lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    unsafe {
        if msg == WM_MEASUREITEM {
            let m = &mut *(lp as *mut MEASUREITEMSTRUCT);
            if m.CtlType != ODT_MENU {
                return false;
            }
            let i = m.itemID.wrapping_sub(FIRST) as usize;
            if let Some(h) = HEIGHTS.get(i) {
                m.itemHeight = (*h * m.itemData as i32 + 48) as u32 / 96;
                m.itemWidth = (MENU_WIDTH as u32 - 24) * m.itemData as u32 / 96;
                return true;
            }
        }
        if msg == WM_DRAWITEM {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            if d.CtlType != ODT_MENU {
                return false;
            }
            let i = d.itemID.wrapping_sub(FIRST) as usize;
            if i >= HEIGHTS.len() {
                return false;
            }
            return ICON.with_borrow(|slot| {
                let Some(t) = slot else { return false };
                paint_row(
                    d.hDC,
                    d.rcItem,
                    i,
                    d.itemState & ODS_SELECTED != 0,
                    i == 6 && d.itemState & ODS_DISABLED != 0,
                    t.data.hIcon,
                    &t.usage,
                    d.itemData as i32,
                );
                true
            });
        }
    }
    false
}
fn populate(menu: HMENU, dpi: usize, visible: bool) -> bool {
    unsafe {
        for i in 0..HEIGHTS.len() {
            let mut name = wide(label(i));
            let item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_ID | MIIM_FTYPE | MIIM_DATA | MIIM_STATE | MIIM_STRING,
                fType: MFT_OWNERDRAW,
                wID: FIRST + i as u32,
                fState: if i < 5 || i == 6 && !visible {
                    MFS_DISABLED
                } else {
                    MFS_ENABLED
                },
                dwItemData: dpi,
                dwTypeData: name.as_mut_ptr(),
                ..Default::default()
            };
            if InsertMenuItemW(menu, i as u32, 1, &item) == 0 {
                return false;
            }
        }
        true
    }
}
fn popup(window: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let brush = CreateSolidBrush(0x151515);
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: brush,
            ..Default::default()
        };
        SetMenuInfo(menu, &info);
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let dpi = GetDpiForWindow(window).max(96) as usize;
        if !populate(menu, dpi, IsWindowVisible(window) != 0) {
            DestroyMenu(menu);
            DeleteObject(brush);
            return;
        }
        SetForegroundWindow(window);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            window,
            ptr::null(),
        ) as u32;
        DestroyMenu(menu);
        DeleteObject(brush);
        PostMessageW(window, WM_NULL, 0, 0);
        match id.wrapping_sub(FIRST) {
            5 => {
                PostMessageW(window, SHOW_JOURNAL, 0, 0);
            }
            6 => {
                ShowWindow(window, SW_HIDE);
            }
            7 => {
                PostMessageW(window, WM_COMMAND, QUIT as usize, 0);
            }
            _ => {}
        }
    }
}

#[test]
#[ignore = "renders local menu previews for visual QA"]
fn tray_previews() {
    unsafe {
        let ico = wide("installer\\tarkov-stats.ico");
        let icon = LoadImageW(
            ptr::null_mut(),
            ico.as_ptr(),
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE,
        ) as HICON;
        assert!(!icon.is_null());
        for (en, dpi) in [
            (false, 96),
            (true, 96),
            (true, 144),
            (false, 120),
            (false, 144),
        ] {
            crate::windows::set_english(en);
            if en {
                assert_eq!(label(5), "Open journal");
                assert!(!state().chars().any(|c| ('А'..='я').contains(&c)));
            }
            let menu = CreatePopupMenu();
            assert!(populate(menu, dpi as usize, true));
            assert_eq!(GetMenuItemCount(menu), 8);
            for i in 5..=7 {
                assert_eq!(GetMenuItemID(menu, i), FIRST + i as u32);
                let mut buf = [0u16; 80];
                let n = GetMenuStringW(menu, i as u32, buf.as_mut_ptr(), 80, MF_BYPOSITION);
                assert_eq!(
                    String::from_utf16_lossy(&buf[..n as usize]),
                    label(i as usize)
                );
            }
            DestroyMenu(menu);
            let width = MENU_WIDTH * dpi / 96;
            let height = HEIGHTS.iter().map(|h| (h * dpi + 48) / 96).sum::<i32>();
            let dc = CreateCompatibleDC(ptr::null_mut());
            let mut bits = ptr::null_mut();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            assert!(!bits.is_null());
            let old = SelectObject(dc, bmp);
            let mut top = 0;
            for (i, h) in HEIGHTS.iter().enumerate() {
                let bottom = top + (h * dpi + 48) / 96;
                paint_row(
                    dc,
                    RECT {
                        left: 0,
                        top,
                        right: width,
                        bottom,
                    },
                    i,
                    i == 5,
                    false,
                    icon,
                    text(
                        "CPU 0,00%   ·   RAM 24,0 МиБ",
                        "CPU 0.00%   ·   RAM 24.0 MiB",
                    ),
                    dpi,
                );
                top = bottom;
            }
            GdiFlush();
            let rgb: Vec<u8> =
                std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0]])
                    .collect();
            let path = format!("../work/compact-tray-{}-{dpi}.png", text("ru", "en"));
            let mut enc = png::Encoder::new(
                std::fs::File::create(path).unwrap(),
                width as u32,
                height as u32,
            );
            enc.set_color(png::ColorType::Rgb);
            enc.write_header().unwrap().write_image_data(&rgb).unwrap();
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
        DestroyIcon(icon);
    }
}
