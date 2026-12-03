use std::{cell::RefCell, collections::BTreeMap, ptr};

use chrono::{DateTime, Days, Local};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    w,
};

use crate::{RaidRow, Shared, TOKEN_ENV, rows, text};

const CLASS: *const u16 = w!("TarkovStatsJournalV3");
const SHOW_JOURNAL: u32 = WM_APP + 1;
const BACKGROUND: u32 = 0x090909;
const PANEL: u32 = 0x111111;
const INPUT: u32 = 0x151717;
const BORDER: u32 = 0x2e3030;
const TEXT: u32 = 0xf2f5f5;
const MUTED: u32 = 0x929898;
const PERIOD: u16 = 101;
const MAP: u16 = 102;
const EXIT: u16 = 103;
const SITE: u16 = 104;

thread_local! {
    static UI: RefCell<Option<Journal>> = const { RefCell::new(None) };
}

const MAPS: &[(&str, &str, &str)] = &[
    ("streets", "Улицы Таркова", "Streets of Tarkov"),
    ("woods", "Лес", "Woods"),
    ("customs", "Таможня", "Customs"),
    ("labs", "Лаборатория", "The Lab"),
    ("factory", "Завод", "Factory"),
    ("interchange", "Развязка", "Interchange"),
    ("shoreline", "Берег", "Shoreline"),
    ("reserve", "Резерв", "Reserve"),
    ("lighthouse", "Маяк", "Lighthouse"),
    ("ground-zero", "Эпицентр", "Ground Zero"),
    ("labyrinth", "Лабиринт", "The Labyrinth"),
    ("terminal", "Терминал", "Terminal"),
    ("icebreaker", "Ледокол", "Icebreaker"),
];

struct Journal {
    data: Shared,
    keep_running: bool,
    raids: Vec<RaidRow>,
    status: String,
    totals: [String; 3],
    period: HWND,
    map: HWND,
    exit: HWND,
    site: HWND,
    history: HWND,
    maps: HWND,
    background: HBRUSH,
    panel: HBRUSH,
    input: HBRUSH,
    border: HBRUSH,
    font: HFONT,
    bold: HFONT,
    title: HFONT,
}

impl Drop for Journal {
    fn drop(&mut self) {
        unsafe {
            for object in [
                self.background,
                self.panel,
                self.input,
                self.border,
                self.font,
                self.bold,
                self.title,
            ] {
                DeleteObject(object);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn label(key: &str) -> &str {
    MAPS.iter()
        .find(|(slug, _, _)| *slug == key)
        .map_or(key, |(_, ru, en)| text(ru, en))
}

pub fn activate() {
    // Setup can open the desktop window just after starting the watcher.
    for _ in 0..20 {
        unsafe {
            let window = FindWindowW(CLASS, ptr::null());
            if !window.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                if pid != 0 {
                    AllowSetForegroundWindow(pid);
                }
                PostMessageW(window, SHOW_JOURNAL, 0, 0);
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

pub fn run(
    data: Shared,
    visible: bool,
    keep_running: bool,
    demo: bool,
) -> Result<(), &'static str> {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class_name = if demo { w!("TarkovStatsDemoV3") } else { CLASS };
        let installed_icon = std::env::current_exe().ok().and_then(|path| {
            let icon = path.with_file_name("tarkov-stats.ico");
            use std::os::windows::ffi::OsStrExt;
            let name: Vec<_> = icon.as_os_str().encode_wide().chain([0]).collect();
            let icon = LoadImageW(
                ptr::null_mut(),
                name.as_ptr(),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            );
            (!icon.is_null()).then_some(icon)
        });
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle_message),
            hInstance: instance,
            lpszClassName: class_name,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: installed_icon.unwrap_or_else(|| LoadIconW(ptr::null_mut(), IDI_APPLICATION)),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(text(
                "Не удалось зарегистрировать окно журнала.",
                "Could not register the journal window.",
            ));
        }
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        });
        let window = CreateWindowExW(
            0,
            class_name,
            wide(text("Tarkov Stats — Мои рейды", "Tarkov Stats — My raids")).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1080,
            740,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if window.is_null() {
            return Err(text(
                "Не удалось открыть журнал Tarkov Stats.",
                "Could not open the Tarkov Stats journal.",
            ));
        }
        let dark: i32 = 1;
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let mut journal = Journal::new(window, instance, data, keep_running)?;
        journal.refresh(window);
        journal.layout(window);
        let first = journal.period;
        UI.with(|ui| *ui.borrow_mut() = Some(journal));
        SetTimer(window, 1, 2000, None);
        if visible {
            ShowWindow(window, SW_SHOWNORMAL);
            SetFocus(first);
        }
        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        UI.with(|ui| ui.borrow_mut().take());
        if let Some(icon) = installed_icon {
            DestroyIcon(icon);
        }
        Ok(())
    }
}

unsafe extern "system" fn handle_message(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    if message == WM_GETMINMAXINFO {
        let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
        info.ptMinTrackSize = POINT { x: 470, y: 545 };
        return 0;
    }
    if message == WM_MEASUREITEM && matches!(wp as u16, PERIOD | MAP) {
        let measure = unsafe { &mut *(lp as *mut MEASUREITEMSTRUCT) };
        measure.itemHeight = 24;
        return 1;
    }
    UI.with(|slot| {
        if let Ok(mut ui) = slot.try_borrow_mut()
            && let Some(ui) = ui.as_mut()
            && let Some(result) = ui.message(window, message, wp, lp)
        {
            return result;
        }
        if message == WM_ERASEBKGND {
            return 1;
        }
        unsafe { DefWindowProcW(window, message, wp, lp) }
    })
}

fn child(
    parent: HWND,
    instance: HINSTANCE,
    class: *const u16,
    text: &str,
    id: u16,
    style: u32,
) -> HWND {
    unsafe {
        CreateWindowExW(
            0,
            class,
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            0,
            0,
            100,
            25,
            parent,
            usize::from(id) as HMENU,
            instance,
            ptr::null(),
        )
    }
}

fn font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -height,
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
            w!("Segoe UI"),
        )
    }
}

fn set_font(window: HWND, font: HFONT) {
    unsafe { SendMessageW(window, WM_SETFONT, font as usize, 1) };
}

fn add_option(window: HWND, text: &str) {
    unsafe { SendMessageW(window, CB_ADDSTRING, 0, wide(text).as_ptr() as LPARAM) };
}

fn place(window: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe { MoveWindow(window, x, y, width, height, 1) };
}

fn list_row(window: HWND, index: usize, texts: &[&str]) {
    unsafe {
        for (column, text) in texts.iter().enumerate() {
            let mut text = wide(text);
            let item = LVITEMW {
                mask: LVIF_TEXT,
                iItem: index as i32,
                iSubItem: column as i32,
                pszText: text.as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(
                window,
                if column == 0 {
                    LVM_INSERTITEMW
                } else {
                    LVM_SETITEMW
                },
                0,
                &item as *const _ as LPARAM,
            );
        }
    }
}

fn prepare_list(window: HWND, columns: &[&str]) {
    unsafe {
        SendMessageW(window, LVM_SETBKCOLOR, 0, PANEL as LPARAM);
        SendMessageW(window, LVM_SETTEXTBKCOLOR, 0, PANEL as LPARAM);
        SendMessageW(window, LVM_SETTEXTCOLOR, 0, TEXT as LPARAM);
        SendMessageW(
            window,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT) as LPARAM,
        );
        for (index, label) in columns.iter().enumerate() {
            let mut text = wide(label);
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH,
                cx: 100,
                pszText: text.as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(
                window,
                LVM_INSERTCOLUMNW,
                index,
                &column as *const _ as LPARAM,
            );
        }
    }
}

impl Journal {
    fn new(
        window: HWND,
        instance: HINSTANCE,
        data: Shared,
        keep_running: bool,
    ) -> Result<Self, &'static str> {
        let period = child(
            window,
            instance,
            w!("COMBOBOX"),
            text("Период", "Period"),
            PERIOD,
            (CBS_DROPDOWNLIST | CBS_HASSTRINGS | CBS_OWNERDRAWFIXED) as u32 | WS_VSCROLL,
        );
        let map = child(
            window,
            instance,
            w!("COMBOBOX"),
            text("Карта", "Map"),
            MAP,
            (CBS_DROPDOWNLIST | CBS_HASSTRINGS | CBS_OWNERDRAWFIXED) as u32 | WS_VSCROLL,
        );
        let exit = child(
            window,
            instance,
            w!("BUTTON"),
            text("Закрыть приложение", "Quit application"),
            EXIT,
            BS_OWNERDRAW as u32,
        );
        let site = child(
            window,
            instance,
            w!("BUTTON"),
            text("На сайт", "Website"),
            SITE,
            BS_OWNERDRAW as u32,
        );
        let history = child(
            window,
            instance,
            WC_LISTVIEWW,
            "",
            105,
            LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER,
        );
        let maps = child(
            window,
            instance,
            WC_LISTVIEWW,
            "",
            106,
            LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER,
        );
        let controls = [period, map, exit, site, history, maps];
        if controls.iter().any(|control| control.is_null()) {
            return Err(text(
                "Не удалось создать элементы журнала.",
                "Could not create the journal controls.",
            ));
        }
        let font = font(15, 400);
        for control in controls {
            set_font(control, font);
        }
        for item in [
            text("Последние 7 дней", "Last 7 days"),
            text("Последние 30 дней", "Last 30 days"),
            text("Весь журнал", "All raids"),
        ] {
            add_option(period, item);
        }
        add_option(map, text("Все карты", "All maps"));
        for (_, ru, en) in MAPS {
            add_option(map, text(ru, en));
        }
        unsafe {
            SendMessageW(period, CB_SETCURSEL, 0, 0);
            SendMessageW(map, CB_SETCURSEL, 0, 0);
        }
        prepare_list(
            history,
            &[
                text("Дата и время", "Date and time"),
                text("Карта", "Map"),
                text("Длительность и перезаходы", "Duration and reconnects"),
            ],
        );
        prepare_list(maps, &[text("Карта", "Map"), text("Рейды", "Raids")]);
        Ok(Self {
            data,
            keep_running,
            raids: vec![],
            status: String::new(),
            totals: ["0".into(), "—".into(), "0".into()],
            period,
            map,
            exit,
            site,
            history,
            maps,
            background: unsafe { CreateSolidBrush(BACKGROUND) },
            panel: unsafe { CreateSolidBrush(PANEL) },
            input: unsafe { CreateSolidBrush(INPUT) },
            border: unsafe { CreateSolidBrush(BORDER) },
            font,
            bold: self::font(23, 650),
            title: self::font(35, 700),
        })
    }

    fn panels(width: i32, height: i32) -> (RECT, RECT) {
        let narrow = width < 750;
        let history = RECT {
            left: 18,
            top: 252,
            right: if narrow { width - 18 } else { width - 244 },
            bottom: if narrow { height - 195 } else { height - 18 },
        };
        let maps = RECT {
            left: if narrow { 18 } else { history.right + 12 },
            top: if narrow { history.bottom + 12 } else { 252 },
            right: width - 18,
            bottom: height - 18,
        };
        (history, maps)
    }

    fn layout(&self, window: HWND) {
        let (width, height) = size(window);
        place(self.exit, width - 285, 14, 174, 30);
        place(self.site, width - 103, 14, 85, 30);
        place(self.period, 18, 206, 180, 160);
        place(self.map, 208, 206, 203, 300);
        let (history, maps) = Self::panels(width, height);
        for (control, panel) in [(self.history, history), (self.maps, maps)] {
            place(
                control,
                panel.left + 8,
                panel.top + 57,
                panel.right - panel.left - 16,
                panel.bottom - panel.top - 65,
            );
        }
        let history_width = history.right - history.left - 36;
        let columns = [108, (history_width / 3).clamp(128, 240), 0];
        let last = (history_width - columns[0] - columns[1]).max(145);
        unsafe {
            for (index, width) in [columns[0], columns[1], last].into_iter().enumerate() {
                SendMessageW(self.history, LVM_SETCOLUMNWIDTH, index, width as LPARAM);
            }
            SendMessageW(
                self.maps,
                LVM_SETCOLUMNWIDTH,
                0,
                (maps.right - maps.left - 79) as LPARAM,
            );
            SendMessageW(self.maps, LVM_SETCOLUMNWIDTH, 1, 45);
            InvalidateRect(window, ptr::null(), 0);
        }
    }

    fn refresh(&mut self, window: HWND) {
        let snapshot = self.data.try_lock().ok().and_then(|app| {
            let status = if app.demo {
                text("Демонстрационные данные", "Demo data")
            } else {
                match (app.state, app.sync) {
                    ("loading", _) => text("Читаем папку Logs…", "Reading Logs…"),
                    ("error", _) => text(
                        "Ошибка чтения логов. Сохранённый журнал доступен.",
                        "Could not read logs. The saved journal is still available.",
                    ),
                    ("path", _) => text(
                        "Папка Logs не найдена. Укажите её в установщике.",
                        "Logs folder not found. Select it in Setup.",
                    ),
                    (_, "auth") => text(
                        "Требуется действующий токен сайта",
                        "A valid website token is required",
                    ),
                    (_, "unavailable") => text(
                        "Сайт пока не принимает журнал",
                        "The website does not accept uploads yet",
                    ),
                    (_, "error") => text(
                        "Ошибка синхронизации, записи сохранены",
                        "Sync failed. Records were saved.",
                    ),
                    (_, "off") => text("Локальный журнал", "Local journal"),
                    _ => text("Синхронизация включена", "Sync enabled"),
                }
            };
            Some((status, rows(&app.db, false).ok()?))
        });
        if let Some((status, raids)) = snapshot {
            if self.status != status {
                self.status = status.into();
                unsafe { InvalidateRect(window, ptr::null(), 0) };
            }
            if self.raids != raids {
                self.raids = raids;
                self.filter(window);
            }
        }
    }

    fn filter(&mut self, window: HWND) {
        let selected_period = unsafe { SendMessageW(self.period, CB_GETCURSEL, 0, 0) };
        let selected_map = unsafe { SendMessageW(self.map, CB_GETCURSEL, 0, 0) };
        let map = usize::try_from(selected_map - 1)
            .ok()
            .and_then(|index| MAPS.get(index))
            .map(|entry| entry.0);
        let cutoff = match selected_period {
            0 => Some(6),
            1 => Some(29),
            _ => None,
        }
        .and_then(|days| Local::now().date_naive().checked_sub_days(Days::new(days)));
        let mut aggregate = BTreeMap::new();
        let mut total = 0;
        let mut reconnects = 0;
        let mut duration = 0i64;
        let mut has_end = false;
        unsafe {
            for control in [self.history, self.maps] {
                SendMessageW(control, WM_SETREDRAW, 0, 0);
                SendMessageW(control, LVM_DELETEALLITEMS, 0, 0);
            }
        }
        for raid in &self.raids {
            if map.is_some_and(|map| raid.map != map) {
                continue;
            }
            let Ok(start) = DateTime::parse_from_rfc3339(&raid.started_at) else {
                continue;
            };
            let local = start.with_timezone(&Local);
            if cutoff.is_some_and(|cutoff| local.date_naive() < cutoff) {
                continue;
            }
            let length = raid
                .ended_at
                .as_ref()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|end| (end - start).num_seconds())
                .filter(|&value| value >= 0);
            let mut details = length.map_or_else(
                || text("Конец не записан", "End not recorded").into(),
                display_duration,
            );
            if let Some(length) = length {
                has_end = true;
                duration += length;
            }
            if raid.reconnects > 0 {
                details.push_str(&format!(
                    "  ·  {} {}",
                    raid.reconnects,
                    text("перез.", "reconnects")
                ));
                if raid.fast_reconnects > 0 {
                    details.push_str(&format!(
                        " ({} {})",
                        raid.fast_reconnects,
                        text("быст.", "fast")
                    ));
                }
            }
            list_row(
                self.history,
                total,
                &[
                    &local
                        .format(text("%d.%m  %H:%M", "%b %d  %H:%M"))
                        .to_string(),
                    label(&raid.map),
                    &details,
                ],
            );
            *aggregate.entry(label(&raid.map)).or_insert(0_u32) += 1;
            total += 1;
            reconnects += raid.reconnects;
        }
        let mut maps: Vec<_> = aggregate.into_iter().collect();
        maps.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
        for (index, (name, count)) in maps.into_iter().enumerate() {
            list_row(self.maps, index, &[name, &count.to_string()]);
        }
        self.totals = [
            total.to_string(),
            if has_end {
                display_duration(duration)
            } else {
                "—".into()
            },
            reconnects.to_string(),
        ];
        unsafe {
            for control in [self.history, self.maps] {
                SendMessageW(control, WM_SETREDRAW, 1, 0);
                InvalidateRect(control, ptr::null(), 0);
            }
            InvalidateRect(window, ptr::null(), 0);
        }
    }

    fn message(&mut self, window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match message {
                WM_SIZE => {
                    if wp as u32 != SIZE_MINIMIZED {
                        self.layout(window);
                    }
                }
                WM_PAINT => self.paint(window),
                WM_TIMER => {
                    if IsWindowVisible(window) != 0 {
                        self.refresh(window);
                    }
                }
                SHOW_JOURNAL => {
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                    self.refresh(window);
                    SetFocus(self.period);
                }
                WM_CLOSE => {
                    if self.keep_running {
                        ShowWindow(window, SW_HIDE);
                    } else {
                        DestroyWindow(window);
                    }
                }
                WM_COMMAND => match (wp as u16, (wp >> 16) as u16) {
                    (PERIOD | MAP, code) if code == CBN_SELCHANGE as u16 => self.filter(window),
                    (EXIT, 0) => {
                        DestroyWindow(window);
                    }
                    (SITE, 0) => {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg("https://tarkovstats.ru/")
                            .env_remove(TOKEN_ENV)
                            .spawn();
                    }
                    _ => return None,
                },
                WM_DRAWITEM => {
                    let item = &*(lp as *const DRAWITEMSTRUCT);
                    let focused = item.itemState & ODS_FOCUS != 0;
                    let selected = item.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0;
                    FillRect(
                        item.hDC,
                        &item.rcItem,
                        if selected { self.border } else { self.input },
                    );
                    if item.CtlType == ODT_BUTTON || item.itemState & ODS_COMBOBOXEDIT != 0 {
                        FrameRect(
                            item.hDC,
                            &item.rcItem,
                            if focused {
                                GetStockObject(WHITE_BRUSH)
                            } else {
                                self.border
                            },
                        );
                    }
                    let mut buffer = [0u16; 128];
                    if item.CtlType == ODT_BUTTON {
                        GetWindowTextW(item.hwndItem, buffer.as_mut_ptr(), buffer.len() as i32);
                    } else if item.CtlType == ODT_COMBOBOX && item.itemID != u32::MAX {
                        let length =
                            SendMessageW(item.hwndItem, CB_GETLBTEXTLEN, item.itemID as usize, 0);
                        if (0..buffer.len() as isize).contains(&length) {
                            SendMessageW(
                                item.hwndItem,
                                CB_GETLBTEXT,
                                item.itemID as usize,
                                buffer.as_mut_ptr() as LPARAM,
                            );
                        }
                    }
                    let end = buffer
                        .iter()
                        .position(|&value| value == 0)
                        .unwrap_or(buffer.len());
                    let value = String::from_utf16_lossy(&buffer[..end]);
                    let rect = item.rcItem;
                    draw_text(
                        item.hDC,
                        &value,
                        rect.left + 8,
                        rect.top + (rect.bottom - rect.top - 18).max(0) / 2,
                        self.font,
                        TEXT,
                        rect.right - rect.left - 14,
                    );
                    return Some(1);
                }
                WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                    let dc = wp as HDC;
                    SetTextColor(dc, TEXT);
                    SetBkColor(dc, INPUT);
                    return Some(self.input as LRESULT);
                }
                _ => return None,
            }
        }
        Some(0)
    }

    fn paint(&self, window: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let (width, height) = size(window);
            FillRect(dc, &paint.rcPaint, self.background);
            let draw = |text, x, y, font, color, max_width| {
                draw_text(dc, text, x, y, font, color, max_width)
            };
            draw("TARKOV STATS", 18, 22, self.font, TEXT, 165);
            FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 59,
                    right: width,
                    bottom: 60,
                },
                self.border,
            );
            draw(
                text("МОИ РЕЙДЫ", "MY RAIDS"),
                18,
                72,
                self.title,
                TEXT,
                width - 36,
            );
            draw(&self.status, 20, 118, self.font, MUTED, width - 40);
            let card = (width - 56) / 3;
            for (i, title) in [
                text("Рейды", "Raids"),
                text("Время рейдов", "Raid duration"),
                text("Перезаходы", "Reconnects"),
            ]
            .into_iter()
            .enumerate()
            {
                let left = 18 + i as i32 * (card + 10);
                let rect = RECT {
                    left,
                    top: 146,
                    right: left + card,
                    bottom: 196,
                };
                FillRect(dc, &rect, self.panel);
                FrameRect(dc, &rect, self.border);
                draw(title, left + 10, 148, self.font, MUTED, card - 17);
                draw(&self.totals[i], left + 10, 165, self.bold, TEXT, card - 17);
            }
            let (history, maps) = Self::panels(width, height);
            for (panel, title) in [
                (history, text("ИСТОРИЯ", "HISTORY")),
                (maps, text("ПО КАРТАМ", "BY MAP")),
            ] {
                FillRect(dc, &panel, self.panel);
                FrameRect(dc, &panel, self.border);
                draw(
                    title,
                    panel.left + 9,
                    panel.top + 7,
                    self.bold,
                    TEXT,
                    panel.right - panel.left - 14,
                );
            }
            let history_width = history.right - history.left - 36;
            draw(
                text("Дата и время", "Date and time"),
                history.left + 12,
                history.top + 37,
                self.font,
                MUTED,
                106,
            );
            draw(
                text("Карта", "Map"),
                history.left + 120,
                history.top + 37,
                self.font,
                MUTED,
                110,
            );
            let third = history.left + 120 + (history_width / 3).clamp(128, 240);
            draw(
                text("Длительность", "Duration"),
                third,
                history.top + 37,
                self.font,
                MUTED,
                history.right - third - 11,
            );
            draw(
                text("Карта", "Map"),
                maps.left + 12,
                maps.top + 37,
                self.font,
                MUTED,
                100,
            );
            draw(
                text("Рейды", "Raids"),
                maps.right - 66,
                maps.top + 37,
                self.font,
                MUTED,
                53,
            );
            EndPaint(window, &paint);
        }
    }
}

fn size(window: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    unsafe { GetClientRect(window, &mut rect) };
    (rect.right, rect.bottom)
}

fn draw_text(dc: HDC, text: &str, x: i32, y: i32, font: HFONT, color: u32, width: i32) {
    let mut text = wide(text);
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut rect = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + 42,
        };
        DrawTextW(
            dc,
            text.as_mut_ptr(),
            -1,
            &mut rect,
            DT_NOPREFIX | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        SelectObject(dc, old);
    }
}

fn display_duration(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    if minutes >= 60 {
        format!(
            "{} {} {} {}",
            minutes / 60,
            text("ч", "h"),
            minutes % 60,
            text("мин", "min")
        )
    } else {
        format!("{minutes} {}", text("мин", "min"))
    }
}
