mod calendar;
use calendar::*;
mod journal;
mod navigation;
mod scroll;
mod settings;
use settings::SettingsLayout;
mod support;
mod update;
mod update_overlay;
use journal::*;
use update::{AUTO_UPDATE, CHECK_UPDATE, UPDATE, Updates};
mod render;
mod tray;
pub(crate) fn update_tray() {
    unsafe {
        let h = FindWindowW(CLASS, ptr::null());
        if !h.is_null() {
            PostMessageW(h, tray::CHANGED, 0, 0);
        }
    }
}
use render::{Canvas, Layer, dip, draw_switch, fill, frame, logical, px, rounded};
use std::{cell::RefCell, collections::BTreeMap, ptr};
use windows_sys::Win32::UI::HiDpi::*;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::{GetFocus, SetFocus as native_focus},
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    w,
};

use crate::{RaidRow, Shared, TOKEN_ENV, rows, text};

const CLASS: *const u16 = w!("TarkovStatsJournalV3");
const SHOW_JOURNAL: u32 = WM_APP + 1;
const OFFER_BORDERLESS: u32 = WM_APP + 2;
const BACKGROUND: u32 = 0x090909;
const PANEL: u32 = 0x111111;
const INPUT: u32 = 0x151717;
const BORDER: u32 = 0x2e3030;
const TEXT: u32 = 0xf2f5f5;
const MUTED: u32 = 0x929898;
const SEASON: u16 = 183;
const PERIOD: u16 = 101;
const MODE: u16 = 123;
const STYLE: u16 = 128;
const ENGLISH: u16 = 129;
const KILLS_TAB: u16 = 140;
const STATS_TAB: u16 = 130;
const ARENA: usize = 4;
const MODES: [&str; 5] = ["", "Regular", "PvpSeason", "Pve", "Arena"];
const GREEN: u32 = 0x8cc961;
const ORANGE: u32 = 0x499df4;
const RED: u32 = 0x6265ed;

#[derive(Default, Copy, Clone)]
struct Stats {
    counts: [u32; 5],
    kills: u32,
    known_kills: u32,
    evidenced_kills: u32,
    kd_raids: u32,
    kd_classified_raids: u32,
    kd_kills: u32,
    kd_deaths: u32,
    kd_pmc: u32,
    kd_other: u32,
    approx: bool,
    raids: u32,
    deaths: u32,
    wins: u32,
    losses: u32,
    seconds: i64,
    timed: u32,
}
impl Stats {
    fn add(&mut self, r: &RaidRow, length: Option<i64>) {
        self.raids += 1;
        if let Some(i) = outcome_index(r) {
            self.counts[i] += 1;
        }
        if let Some(combat) = &r.combat {
            use crate::combat::KillCount;
            match combat.kill_total() {
                KillCount::Exact(k) => {
                    self.kills += k;
                    self.known_kills += 1;
                    self.evidenced_kills += 1;
                    // K/D remains a cohort with exact counts and known outcomes.
                    // Faction totals are lower bounds until every row is classified.
                    if outcome_index(r).is_some() && r.arena.is_none() {
                        self.kd_raids += 1;
                        self.kd_kills += k;
                        let pmc = combat.pmc_kills();
                        let other = combat.other_kills();
                        if let KillCount::Exact(n) | KillCount::AtLeast(n) = pmc {
                            self.kd_pmc += n;
                        }
                        if let KillCount::Exact(n) | KillCount::AtLeast(n) = other {
                            self.kd_other += n;
                        }
                        if matches!(pmc, KillCount::Exact(_))
                            && matches!(other, KillCount::Exact(_))
                        {
                            self.kd_classified_raids += 1;
                        }
                        self.kd_deaths += u32::from(r.outcome.as_deref() == Some("killed"));
                    }
                }
                KillCount::AtLeast(k) => {
                    self.kills += k;
                    self.evidenced_kills += 1;
                }
                KillCount::Unknown => {}
            }
        }
        if length.is_some() && actual(r).is_none() {
            self.approx = true;
        }
        if let Some(m) = &r.arena {
            self.deaths += m.deaths;
        }
        match r.outcome.as_deref() {
            Some("survived") => self.wins += 1,
            Some("killed" | "missing" | "runner" | "left") => self.losses += 1,
            _ => {}
        }
        if let Some(t) = length {
            self.seconds += t;
            self.timed += 1;
        }
    }
    fn kills_label(self) -> String {
        use crate::combat::KillCount;
        if self.evidenced_kills == 0 {
            KillCount::Unknown.label()
        } else if self.known_kills == self.raids {
            KillCount::Exact(self.kills).label()
        } else {
            KillCount::AtLeast(self.kills).label()
        }
    }
    fn faction_kd(self, count: u32) -> String {
        if self.kd_deaths == 0 {
            return "-".into();
        }
        if self.kd_classified_raids == self.kd_raids {
            return format!("{:.2}", count as f64 / self.kd_deaths as f64);
        }
        if count == 0 {
            return "-".into();
        }
        // Floor the displayed lower bound so rounding cannot overstate it.
        let hundredths = u64::from(count) * 100 / u64::from(self.kd_deaths);
        format!("\u{2265} {}.{:02}", hundredths / 100, hundredths % 100)
    }
    fn kd(self) -> String {
        if self.kd_deaths == 0 {
            return "—".into();
        }
        format!("{:.2}", self.kd_kills as f64 / self.kd_deaths as f64)
    }
    fn rate(self) -> String {
        let known = self.wins + self.losses;
        if known == 0 {
            "—".into()
        } else {
            format!("{:.0}%", 100. * self.wins as f64 / known as f64)
        }
    }
    fn color(self) -> u32 {
        let known = self.wins + self.losses;
        if known == 0 {
            return 0xbeb9b5;
        }
        let [w, d, r, m, l] = self.counts;
        let pairs = w.min(d);
        let weights = [
            (w - pairs, GREEN),
            (d - pairs, RED),
            (2 * pairs, ORANGE),
            (r, 0xffffff),
            (m, MISSING),
            (l, YELLOW),
        ];
        let channel = |i: u32| {
            (weights
                .iter()
                .map(|(n, c)| n * ((c >> i) & 255))
                .sum::<u32>()
                / known)
                << i
        };
        channel(0) | channel(8) | channel(16)
    }
}

fn journal_revision(db: &rusqlite::Connection) -> rusqlite::Result<(u64, i64)> {
    Ok((
        db.total_changes(),
        db.query_row("PRAGMA data_version", [], |row| row.get(0))?,
    ))
}

fn map_anchor(previous: &[(String, u32)], top: usize, maps: &[(String, u32)]) -> usize {
    previous
        .get(top)
        .and_then(|(id, _)| maps.iter().position(|m| m.0 == *id))
        .unwrap_or(top.min(maps.len().saturating_sub(1)))
}

fn enough_maps(raids: &[RaidRow], role: usize) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    raids
        .iter()
        .filter(|r| {
            r.arena.is_none() && (role == 0 || r.role.as_deref() == Some(["", "pmc", "scav"][role]))
        })
        .any(|r| seen.insert(r.map.as_str()) && seen.len() >= 5)
}
fn rank_maps(stats: &BTreeMap<String, Stats>, mode: usize, mature: bool) -> Vec<(String, u32)> {
    // Count only maps in the active period, mode, role and day, before the map filter.
    let mut counts: BTreeMap<_, _> = stats
        .iter()
        .filter(|(_, v)| v.raids > 0)
        .map(|(slug, v)| (slug.clone(), v.raids))
        .collect();
    if mode != ARENA && !mature && counts.len() < 5 {
        for (slug, _, _) in MAPS {
            counts.entry((*slug).to_owned()).or_default();
        }
    }
    let mut maps: Vec<_> = counts.into_iter().collect();
    maps.sort_by(|(a, ac), (b, bc)| bc.cmp(ac).then_with(|| label(a).cmp(label(b))));
    maps
}
fn scav_order(maps: &mut [(String, u32)], pmc: &BTreeMap<String, u32>) {
    // rank_maps already orders ties by the active role's counts and label.
    maps.sort_by_key(|(slug, _)| std::cmp::Reverse(pmc.get(slug).copied().unwrap_or_default()));
}
fn mode_name(i: usize) -> &'static str {
    [
        text("Все режимы", "All modes"),
        "PvP",
        text("PvP сезон", "PvP season"),
        "PvE",
        "Arena",
    ][i]
}
fn mode_label(r: &RaidRow) -> &'static str {
    MODES
        .iter()
        .position(|m| Some(*m) == r.mode.as_deref())
        .map(mode_name)
        .unwrap_or("—")
}
fn result_label(r: &RaidRow) -> &'static str {
    match r.outcome.as_deref() {
        Some("survived") => text("Выжил", "Survived"),
        Some("killed") => text("Убит", "Killed"),
        Some("runner") => text("Пробежка", "Run-through"),
        Some("left") => text("Дезертир", "Left raid"),
        Some("missing") => text("Пропал без вести", "Missing in action"),
        _ => text("Неизвестно", "Unknown"),
    }
}
const SITE: u16 = 104;
const HISTORY: u16 = 105;
const MAPS_LIST: u16 = 106;
const HOME: u16 = 107;
const SETTINGS: u16 = 108;
const ALL_DAYS: u16 = 109;
const PROFILE: u16 = 110;
const AUTOSTART: u16 = 111;
const SYNC: u16 = 112;
const LANGUAGE: u16 = 113;
const UNINSTALL: u16 = 114;
const QUIT: u16 = 115;
const OCR: u16 = 118;
const SUPPORT: u16 = 991;
const RESET_LAYOUT: u16 = 990;
const COMBAT: u16 = 131;
const BG_CAPTURE: u16 = 132;
const BORDERLESS: u16 = 133;

const TO_TRAY: u16 = 134;
const NOTIFY_SAVED: u16 = 135;
const VOLUME: u16 = 136;
const TEST_SOUND: u16 = 137;
const VOLUME_LABEL: u16 = 138;
const SHARE_POLICY: u16 = 141;
const SHARE_DISCLOSURE: u16 = 142;
const BACK: u16 = 119;
const RAID_TAB: u16 = 995;
const PREV: u16 = 120;
const NEXT: u16 = 121;

const FADE: usize = 3;
const FIRST_DAY: u16 = 200;
const CALENDAR_DAYS: usize = 42;
const MAP_TILE_BYTES: usize = 40 * 30 * 4;
const MAP_TILES: &[u8] = include_bytes!("../assets/map-thumbnails/tiles.bgra");
const TILE_MAPS: &[&str] = &[
    "",
    "streets",
    "woods",
    "customs",
    "labs",
    "factory",
    "interchange",
    "shoreline",
    "reserve",
    "lighthouse",
    "ground-zero",
    "terminal",
    "icebreaker",
    "labyrinth",
];

thread_local! {
    static RETURN_LISTS: std::cell::Cell<Option<[HWND; 2]>> = const { std::cell::Cell::new(None) };
    static DEFERRED_PAINT: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static BORDER_OFFERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static UI: RefCell<Option<Journal>> = const { RefCell::new(None) };
}

// Claim only an eligible interactive opening; guard against nested message
// loops and repeated tray/shortcut activation without persisting transient errors.
fn claim_border_prompt(attempted: &std::cell::Cell<bool>, eligible: bool) -> bool {
    eligible && !attempted.replace(true)
}

fn queue_border_prompt(window: HWND) {
    unsafe {
        PostMessageW(window, OFFER_BORDERLESS, 0, 0);
    }
}

fn offer_border_prompt(window: HWND) {
    let ready = UI.with(|slot| {
        slot.try_borrow().is_ok_and(|ui| {
            ui.as_ref().is_some_and(|j| {
                !j.demo && j.update_overlay.is_none() && !j.fade.is_some_and(|(_, hiding)| hiding)
            })
        })
    });
    let interactive = ready
        && unsafe {
            IsWindowVisible(window) != 0
                && IsIconic(window) == 0
                && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(window) != 0
        };
    if !interactive || !crate::windows::border_offer_needed() {
        return;
    }
    if !BORDER_OFFERED.with(|attempted| claim_border_prompt(attempted, true)) {
        return;
    }
    // Native modal dialogs pump window messages: do not hold UI's RefCell.
    crate::windows::offer_borderless(window);
    UI.with(|slot| {
        if let Ok(mut ui) = slot.try_borrow_mut()
            && let Some(j) = ui.as_mut()
        {
            j.borderless = crate::windows::borderless();
            j.setting_labels();
        }
    });
    flush_paint(window);
}

#[test]
fn border_prompt_claims_the_first_eligible_window_only() {
    let attempted = std::cell::Cell::new(false);
    assert!(!claim_border_prompt(&attempted, false));
    assert!(!attempted.get()); // hidden/background launch is not a decision
    assert!(claim_border_prompt(&attempted, true));
    assert!(!claim_border_prompt(&attempted, true)); // shortcut/tray or modal re-entry
    assert!(!claim_border_prompt(&attempted, false));
}

fn defer_paint(control: HWND) {
    DEFERRED_PAINT.with_borrow_mut(|pending| {
        if !pending.contains(&control) {
            pending.push(control);
        }
    });
}
fn flush_paint(window: HWND) {
    DEFERRED_PAINT.with_borrow_mut(|pending| unsafe {
        for child in pending.drain(..) {
            if child == window || IsChild(window, child) != 0 {
                InvalidateRect(child, ptr::null(), 0);
            }
        }
    });
    // Paint both lists before processing more input, once the Journal borrow is released.
    // Take the request first because painting can synchronously re-enter the window proc.
    if let Some(lists) = RETURN_LISTS.take() {
        for list in lists {
            unsafe {
                if IsChild(window, list) != 0 && IsWindowVisible(list) != 0 {
                    UpdateWindow(list);
                }
            }
        }
    }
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
    ("end-of-the-line", "End of the Line", "End of the Line"),
];

struct Journal {
    data: Shared,
    demo: bool,
    keep_running: bool,
    raids: Vec<RaidRow>,
    status: String,
    summary: [Stats; 3],
    median_seconds: Option<i64>,
    kill_motion: Option<scroll::Motion>,
    period_label: HWND,
    period: HWND,
    regular_period: usize,
    navigation: navigation::Navigation,
    db_revision: Option<(u64, i64)>,
    history_ready: bool,
    season_picker: HWND,
    season_start: NaiveDate,
    role: usize,
    base_mode: usize,
    month: NaiveDate,
    extra: [HWND; 10],
    update_button: HWND,
    auto_update_button: HWND,
    manual_update_button: HWND,
    auto_updates: bool,
    updates: Updates,
    update_overlay: Option<update_overlay::Overlay>,
    manual_check: bool,
    hover: Option<usize>,
    xp_animation: Option<std::time::Instant>,
    detail_offset: usize,
    kill_wheel: i32,
    filters: FilterMotion,
    chosen: Option<String>,
    modes: [HWND; 5],
    has_arena: bool,
    design: usize,
    switch_design: HWND,
    mode: usize,
    site: HWND,
    home: HWND,
    settings: HWND,
    all_days: HWND,
    profile: HWND,
    calendar: Vec<HWND>,
    setting_buttons: [HWND; 17],
    english: HWND,
    kills_tab: HWND,
    stats_tab: HWND,
    show_stats: bool,

    account: &'static str,
    sync: bool,
    ocr: bool,
    combat: bool,
    background: bool,
    borderless: bool,
    close_to_tray: bool,
    notify: bool,
    volume: u32,
    settings_open: bool,
    selected_day: Option<NaiveDate>,
    range: RangeControls,
    map_mature: [bool; 3],
    calendar_start: NaiveDate,
    today: NaiveDate,
    calendar_counts: BTreeMap<NaiveDate, Stats>,
    ranked_maps: Vec<(String, u32)>,
    map_role: usize,
    map_stats: BTreeMap<String, Stats>,
    bars: [HWND; 2],
    history: HWND,
    entries: Vec<usize>,
    detail: Option<String>,
    nav: [HWND; 3],
    rowsize: [HIMAGELIST; 2],

    fade: Option<(std::time::Instant, bool)>,
    maps: HWND,
    font: HFONT,
    small: HFONT,
    heading: HFONT,
    bold: HFONT,
    title: HFONT,
}

impl Drop for Journal {
    fn drop(&mut self) {
        unsafe {
            for list in self.rowsize {
                if list != 0 {
                    ImageList_Destroy(list);
                }
            }
            for object in [self.font, self.small, self.heading, self.bold, self.title] {
                DeleteObject(object);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn label(key: &str) -> &str {
    match key {
        "arena-bay5" => return "Bay 5",
        "arena-bowl" => return "Bowl",
        "arena-equator" => return "Equator",
        "arena-autoservice" => return text("Автосервис", "Auto Service"),
        _ => {}
    }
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
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        render::set_dpi(GetDpiForSystem());
        render::init().map_err(|_| {
            text(
                "Не удалось запустить Direct2D",
                "Direct2D initialization failed",
            )
        })?;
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
            dwICC: ICC_LISTVIEW_CLASSES | ICC_DATE_CLASSES | ICC_PROGRESS_CLASS,
        });
        let window = CreateWindowExW(
            if demo && !visible {
                WS_EX_NOACTIVATE
            } else {
                0
            },
            class_name,
            wide(text("Tarkov Stats — Мои рейды", "Tarkov Stats — My raids")).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            px(1080),
            px(740),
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
        render::set_dpi(GetDpiForWindow(window));
        let dark: i32 = 1;
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let mut journal = Journal::new(window, instance, data, keep_running, demo)?;
        journal.check_on_open();
        journal.refresh(window);
        journal.filter(window);
        journal.layout(window);
        let first = journal.extra[0];
        if visible {
            journal.fade_window(window, false);
        }
        UI.with(|ui| *ui.borrow_mut() = Some(journal));
        if !demo {
            tray::install(window, class.hIcon);
        }
        SetTimer(window, 1, 2000, None);

        if visible {
            ShowWindow(window, SW_SHOWNORMAL);
            focus_control(first);
            queue_border_prompt(window);
        }
        let mut message = MSG::default();
        loop {
            // Keyboard shortcuts can change the view outside handle_message.
            flush_paint(window);
            let result = GetMessageW(&mut message, ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            if UI.with(|ui| {
                ui.borrow()
                    .as_ref()
                    .is_some_and(|j| j.update_overlay.is_some())
            }) {
                TranslateMessage(&message);
                DispatchMessageW(&message);
                continue;
            }
            // Consume both halves here so a child control cannot synthesize a second browser command.
            if matches!(
                message.message,
                WM_XBUTTONDOWN | WM_XBUTTONDBLCLK | WM_XBUTTONUP
            ) && (message.hwnd == window || IsChild(window, message.hwnd) != 0)
                && matches!(message.wParam >> 16, 1 | 2)
            {
                if message.message == WM_XBUTTONUP {
                    SendMessageW(
                        window,
                        WM_APPCOMMAND,
                        window as usize,
                        ((message.wParam >> 16) << 16) as LPARAM,
                    );
                }
                continue;
            }
            if message.message == WM_KEYDOWN {
                if GetDlgCtrlID(message.hwnd) == VOLUME as i32 && matches!(message.wParam, 13 | 27)
                {
                    if message.wParam == 27 {
                        UI.with(|ui| {
                            if let Some(j) = ui.borrow().as_ref() {
                                j.reset_volume();
                            }
                        });
                    }
                    native_focus(GetDlgItem(window, TEST_SOUND as i32));
                    continue;
                }
                if message.wParam == 27
                    && UI.with(|ui| {
                        ui.borrow()
                            .as_ref()
                            .is_some_and(|j| j.settings_open || j.detail.is_some())
                    })
                {
                    SendMessageW(window, WM_COMMAND, BACK as usize, 0);
                    continue;
                }
                if message.wParam == 13 && GetDlgCtrlID(message.hwnd) == HISTORY as i32 {
                    let i = SendMessageW(
                        message.hwnd,
                        LVM_GETNEXTITEM,
                        usize::MAX,
                        LVNI_FOCUSED as LPARAM,
                    );
                    UI.with(|ui| {
                        if let Some(j) = ui.borrow_mut().as_mut() {
                            j.track_change(false, |j| j.open_raid(window, i.max(0) as usize));
                        }
                    });
                    continue;
                }
                let id = GetDlgCtrlID(message.hwnd) as u16;
                let step = match message.wParam as u32 {
                    0x25 => -1,
                    0x27 => 1,
                    0x26 => -7,
                    0x28 => 7,
                    _ => 0,
                };
                if matches!(step, -1 | 1) && matches!(id, HOME | RAID_TAB) {
                    let tab = if step < 0 { HOME } else { RAID_TAB };
                    let ctrl = GetDlgItem(window, tab as i32);
                    if windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(ctrl) != 0 {
                        SendMessageW(window, WM_COMMAND, tab as usize, 0);
                        native_focus(ctrl);
                    }
                    continue;
                }
                if matches!(step, -1 | 1) && matches!(id, KILLS_TAB | STATS_TAB) {
                    let tab = if step < 0 { KILLS_TAB } else { STATS_TAB };
                    SendMessageW(window, WM_COMMAND, tab as usize, 0);
                    native_focus(GetDlgItem(window, tab as i32));
                    continue;
                }
                if step != 0
                    && matches!(id, BACK | NEXT | PREV | KPREV | KNEXT)
                    && IsWindowVisible(GetDlgItem(window, NEXT as i32)) != 0
                {
                    SendMessageW(
                        window,
                        WM_COMMAND,
                        if step < 0 { PREV } else { NEXT } as usize,
                        0,
                    );
                    continue;
                }
                if (FIRST_DAY..FIRST_DAY + CALENDAR_DAYS as u16).contains(&id)
                    && step != 0
                    && UI.with(|ui| {
                        ui.borrow_mut().as_mut().is_some_and(|ui| {
                            ui.track_change(false, |ui| {
                                ui.select_day(window, i32::from(id - FIRST_DAY) + step)
                            });
                            true
                        })
                    })
                {
                    continue;
                }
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
    if wp == 0
        && matches!(message, WM_DRAWITEM | WM_MEASUREITEM)
        && (tray::menu_draw(message, lp) || map_menu_draw(message, lp))
    {
        return 1;
    }
    if tray::handle(window, message, wp, lp) {
        return 0;
    }
    if message == OFFER_BORDERLESS {
        offer_border_prompt(window);
        return 0;
    }
    if message == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    if message == WM_DPICHANGED {
        let dpi = (wp & 0xffff) as u32;
        render::set_dpi(dpi);
        let r = unsafe { *(lp as *const RECT) };
        UI.with(|slot| {
            if let Ok(mut state) = slot.try_borrow_mut()
                && let Some(ui) = state.as_mut()
            {
                unsafe {
                    for h in [ui.history, ui.maps] {
                        SendMessageW(h, LVM_SETIMAGELIST, LVSIL_SMALL as usize, 0);
                    }
                    for list in ui.rowsize {
                        if list != 0 {
                            ImageList_Destroy(list);
                        }
                    }
                    ui.rowsize = row_lists();
                    SendMessageW(ui.period, CB_SETITEMHEIGHT, usize::MAX, px(31) as LPARAM);
                    SendMessageW(ui.period, CB_SETITEMHEIGHT, 0, px(24) as LPARAM);
                }
            }
        });
        unsafe {
            SetWindowPos(
                window,
                ptr::null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        return 0;
    }
    if message == WM_GETMINMAXINFO {
        let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
        info.ptMinTrackSize = POINT {
            x: px(490),
            y: px(700),
        };
        return 0;
    }
    if message == WM_MEASUREITEM && wp as u16 == PERIOD {
        let measure = unsafe { &mut *(lp as *mut MEASUREITEMSTRUCT) };
        measure.itemHeight = px(24) as u32;
        return 1;
    }
    // A window can synchronously ask for a paint while controls are being hidden.
    // Always supply a dark brush even before the journal is available.
    if message == WM_ERASEBKGND {
        return 1;
    }
    if matches!(
        message,
        WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX
    ) {
        unsafe {
            let dc = wp as HDC;
            let share_notice =
                message == WM_CTLCOLORSTATIC && GetDlgCtrlID(lp as HWND) == SHARE_DISCLOSURE as i32;
            let bg = if share_notice { PANEL } else { INPUT };
            SetTextColor(dc, if share_notice { MUTED } else { TEXT });
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
    }
    UI.with(|slot| {
        if let Ok(mut ui) = slot.try_borrow_mut() {
            let result = ui.as_mut().and_then(|j| j.message(window, message, wp, lp));
            drop(ui);
            flush_paint(window);
            if let Some(result) = result {
                return result;
            }
        } else if message == WM_PAINT || (message == WM_DRAWITEM && wp != 0 && lp != 0) {
            // Avoid painting half-applied filters or spinning a nested dialog loop.
            unsafe {
                if message == WM_PAINT {
                    ValidateRect(window, ptr::null());
                    defer_paint(window);
                } else {
                    defer_paint((*(lp as *const DRAWITEMSTRUCT)).hwndItem);
                }
            }
            return 1;
        }
        unsafe { DefWindowProcW(window, message, wp, lp) }
    })
}

unsafe fn focus_control(control: HWND) {
    unsafe {
        let root = GetAncestor(control, GA_ROOT);
        if GetWindowLongW(root, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE == 0 {
            native_focus(control);
        }
    }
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
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | style,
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
    face(height, weight, 0)
}
fn face(height: i32, weight: i32, design: usize) -> HFONT {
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
            match design {
                1 => w!("Segoe UI Variable Display"),
                2 => w!("Bahnschrift"),
                _ => w!("Segoe UI"),
            },
        )
    }
}

fn set_font(window: HWND, font: HFONT) {
    unsafe { SendMessageW(window, WM_SETFONT, font as usize, 1) };
}

fn set_caption(window: HWND, title: &str) {
    layout_caption(window, title, true);
}

fn layout_caption(window: HWND, title: &str, force: bool) {
    unsafe {
        let caption = wide(title);
        let mut current = [0u16; 128];
        let changed = caption.len() > current.len() || {
            let n =
                GetWindowTextW(window, current.as_mut_ptr(), current.len() as i32).max(0) as usize;
            current[..=n] != caption[..]
        };
        if changed {
            SetWindowTextW(window, caption.as_ptr());
        }
        if changed || force {
            InvalidateRect(window, ptr::null(), 0);
        }
    }
}

fn set_period(control: HWND, index: usize) {
    unsafe {
        // Avoid native intermediate painting during the owner-drawn selection change.
        SendMessageW(control, WM_SETREDRAW, 0, 0);
        SendMessageW(control, CB_SETCURSEL, index, 0);
        SendMessageW(control, WM_SETREDRAW, 1, 0);
        InvalidateRect(control, ptr::null(), 0);
    }
}

fn add_option(window: HWND, text: &str) {
    unsafe { SendMessageW(window, CB_ADDSTRING, 0, wide(text).as_ptr() as LPARAM) };
}

// Native checkboxes keep keyboard handling and expose their checked state to UI Automation.
unsafe extern "system" fn toggle_style(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_ERASEBKGND {
            return 1;
        }
        if matches!(message, WM_PAINT | WM_PRINTCLIENT) {
            let mut paint = PAINTSTRUCT::default();
            let dc = if message == WM_PAINT {
                BeginPaint(window, &mut paint)
            } else {
                wp as HDC
            };
            if dc.is_null() {
                return 0;
            }
            let mut rect = RECT::default();
            GetClientRect(window, &mut rect);
            let Some(pass) = Canvas::begin(
                dc,
                rect,
                if GetDlgCtrlID(window) == PERIOD as i32 {
                    Layer::Combo
                } else {
                    Layer::Switch
                },
            ) else {
                if message == WM_PAINT {
                    EndPaint(window, &paint);
                }
                return 0;
            };
            let dc = &pass;
            let rect = logical(rect);
            let mut buffer = [0u16; 128];
            let n = GetWindowTextW(window, buffer.as_mut_ptr(), 128).max(0) as usize;
            let title = String::from_utf16_lossy(&buffer[..n]);
            let hint = match GetDlgCtrlID(window) as u16 {
                TO_TRAY => text("По крестику", "On window close"),
                NOTIFY_SAVED => text("Громкость · 5–100%", "Volume · 5–100%"),
                AUTOSTART => text("При входе", "At sign-in"),
                AUTO_UPDATE => text("Проверка при запуске", "Check at startup"),
                SYNC => match GetWindowLongPtrW(window, GWLP_USERDATA) {
                    1 | 2 => text(
                        "Для общей статистики Tarkov Stats",
                        "For Tarkov Stats community statistics",
                    ),
                    3 => text("Ключ установки отклонён", "Installation key not accepted"),
                    4 => text("Нет ожидающих отправки", "Nothing queued"),
                    5 => text(
                        "Подключение пока не проверено",
                        "Connection not verified yet",
                    ),
                    6 => text("Сайт не принимает журнал", "Uploads unavailable"),
                    7 => text("Ошибка передачи данных", "Upload failed"),
                    8 => text("Некоторые данные только на ПК", "Some data stayed local"),
                    9 => text(
                        "Не принято · данные на ПК",
                        "Not accepted · kept on this PC",
                    ),
                    10 => text("Приём ограничен · ожидание", "Intake limited · queued"),
                    _ => text("Ожидает проверки", "Not checked yet"),
                },
                COMBAT if !crate::windows::combat_details_enabled() => text(
                    "Без имён, оружия и дистанции",
                    "No names, weapons or distances",
                ),
                COMBAT => text("Имена остаются на ПК", "Names stay on this PC"),
                BG_CAPTURE => text(
                    "Только окно игры после рейда",
                    "Game window only after raids",
                ),
                BORDERLESS => text(
                    "Требуется разрешение Windows",
                    "Requires Windows permission",
                ),
                OCR if crate::windows::save_raid_screens() => text(
                    "Снимки итогов остаются на этом ПК",
                    "Raid screens saved on this PC",
                ),
                OCR if crate::outcomes::sheet::enabled() => text(
                    "Диагностика · миниатюры на этом ПК",
                    "Diagnostics · thumbnails on this PC",
                ),
                OCR => text(
                    "Только окно игры. Снимки не сохраняются",
                    "Game window only. No screenshots saved",
                ),
                _ => text(
                    "Удалять старые логи после импорта",
                    "Delete old log files after import",
                ),
            };
            let on = SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
            let focus = GetFocus() == window;
            fill(dc, &rect, PANEL);
            let font = SendMessageW(window, WM_GETFONT, 0, 0) as HFONT;
            let top = (rect.bottom - 36) / 2;
            draw_text(dc, &title, 10, top, font, TEXT, rect.right - 80);
            draw_text(dc, hint, 10, top + 19, font, MUTED, rect.right - 80);
            let x = rect.right - 56;
            let y = (rect.bottom - 24) / 2;
            draw_switch(dc, x, y, on);
            if focus {
                let focus_rect = RECT {
                    left: x - 5,
                    top: y - 5,
                    right: x + 51,
                    bottom: y + 29,
                };
                frame(dc, &focus_rect, TEXT);
            }
            drop(pass);
            if message == WM_PAINT {
                EndPaint(window, &paint);
            }
            return 0;
        }
        let result = DefSubclassProc(window, message, wp, lp);
        if matches!(
            message,
            WM_SETFOCUS | WM_KILLFOCUS | BM_SETCHECK | BM_SETSTATE | WM_SETTEXT
        ) {
            InvalidateRect(window, ptr::null(), 0);
        }
        result
    }
}

unsafe extern "system" fn filter_style(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        let picker = matches!(GetDlgCtrlID(window) as u16, SEASON | DATE_START | DATE_END);
        // The native editor exposes the active day/month/year to keyboard users.
        if picker && GetFocus() == window && matches!(message, WM_PAINT | WM_PRINTCLIENT) {
            return DefSubclassProc(window, message, wp, lp);
        }
        if matches!(message, WM_PAINT | WM_PRINTCLIENT) {
            let mut paint = PAINTSTRUCT::default();
            let dc = if message == WM_PAINT {
                BeginPaint(window, &mut paint)
            } else {
                wp as HDC
            };
            if dc.is_null() {
                return 0;
            }
            let mut rect = RECT::default();
            GetClientRect(window, &mut rect);
            let Some(pass) = Canvas::begin(
                dc,
                rect,
                if GetDlgCtrlID(window) == PERIOD as i32 {
                    Layer::Combo
                } else {
                    Layer::Switch
                },
            ) else {
                if message == WM_PAINT {
                    EndPaint(window, &paint);
                }
                return 0;
            };
            let dc = &pass;
            let rect = logical(rect);
            fill(dc, &rect, BACKGROUND);
            let focused = GetFocus() == window;
            rounded(dc, rect, INPUT, if focused { TEXT } else { BORDER }, 10);
            let mut value = [0u16; 128];
            let length = if picker {
                GetWindowTextW(window, value.as_mut_ptr(), value.len() as i32) as isize
            } else {
                let current = SendMessageW(window, CB_GETCURSEL, 0, 0) as usize;
                let len = SendMessageW(window, CB_GETLBTEXTLEN, current, 0);
                if (0..value.len() as isize).contains(&len) {
                    SendMessageW(window, CB_GETLBTEXT, current, value.as_mut_ptr() as LPARAM);
                }
                len
            };
            if (0..value.len() as isize).contains(&length) {
                let mut caption = String::from_utf16_lossy(&value[..length as usize]);
                if GetDlgCtrlID(window) == PERIOD as i32
                    && let Some((a, b)) =
                        UI.with(|slot| slot.try_borrow().ok()?.as_ref()?.custom_span())
                {
                    caption = if a == b {
                        a.format("%d.%m.%Y").to_string()
                    } else {
                        format!("{} – {}", a.format("%d.%m"), b.format("%d.%m"))
                    };
                }
                draw_text(
                    dc,
                    &caption,
                    10,
                    (rect.bottom - 18).max(0) / 2,
                    SendMessageW(window, WM_GETFONT, 0, 0) as HFONT,
                    TEXT,
                    rect.right - 32,
                );
            }
            render::dropdown_chevron(dc, rect, TEXT);
            drop(pass);
            if message == WM_PAINT {
                EndPaint(window, &paint);
            }
            return 0;
        }
        let result = DefSubclassProc(window, message, wp, lp);
        if matches!(
            message,
            WM_SETFOCUS | WM_KILLFOCUS | CB_SETCURSEL | CB_SHOWDROPDOWN
        ) {
            InvalidateRect(window, ptr::null(), 0);
        }
        result
    }
}

fn place(window: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe {
        let (width, height) = (px(x + width) - px(x), px(y + height) - px(y));
        let (x, y) = (px(x), px(y));
        let mut current = RECT::default();
        let mut origin = POINT::default();
        let parent = GetParent(window);
        // A combo's window rect is its collapsed height, not its drop-down height.
        let mut class = [0u16; 16];
        GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        let combo = class.starts_with(&[67, 111, 109, 98, 111, 66, 111, 120, 0]);
        if !combo
            && GetWindowRect(window, &mut current) != 0
            && ClientToScreen(parent, &mut origin) != 0
            && (
                current.left - origin.x,
                current.top - origin.y,
                current.right - current.left,
                current.bottom - current.top,
            ) == (x, y, width, height)
        {
            return;
        }
        if MoveWindow(window, x, y, width, height, 0) != 0 && IsWindowVisible(window) != 0 {
            InvalidateRect(window, ptr::null(), 0);
        }
    }
}

// Reserve the same system gutter whether or not this particular filter needs it.
// Column widths are physical pixels, so round once for the whole row.
fn list_width_px(window: HWND) -> i32 {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(window, &mut r);
        (r.right - r.left - GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(window)) - 2)
            .max(0)
    }
}
fn row_lists() -> [HIMAGELIST; 2] {
    [39, 50].map(|h| unsafe { ImageList_Create(1, px(h), ILC_COLOR32, 1, 0) })
}
fn prepare_list(window: HWND, columns: &[&str]) {
    unsafe {
        SetWindowTheme(window, w!("DarkMode_Explorer"), ptr::null());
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
        demo: bool,
    ) -> Result<Self, &'static str> {
        // Native UI Automation associates a combo with the preceding static label.
        let period_label = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                wide(text("Период", "Period")).as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                0,
                0,
                window,
                184 as HMENU,
                instance,
                ptr::null(),
            )
        };
        let period = child(
            window,
            instance,
            w!("COMBOBOX"),
            text("Период", "Period"),
            PERIOD,
            (CBS_DROPDOWNLIST | CBS_HASSTRINGS | CBS_OWNERDRAWFIXED) as u32 | WS_VSCROLL,
        );
        let button = |id, title| {
            child(
                window,
                instance,
                w!("BUTTON"),
                title,
                id,
                if matches!(
                    id,
                    AUTOSTART
                        | SYNC
                        | OCR
                        | COMBAT
                        | BG_CAPTURE
                        | BORDERLESS
                        | TO_TRAY
                        | NOTIFY_SAVED
                        | AUTO_UPDATE
                ) {
                    BS_CHECKBOX as u32
                } else {
                    BS_OWNERDRAW as u32
                },
            )
        };
        let nav = [
            button(RAID_TAB, text("Рейд", "Raid")),
            button(PREV, text("←  Новее", "←  Newer")),
            button(NEXT, text("Старее  →", "Older  →")),
        ];
        let range = RangeControls::new(window, instance, &button);
        let modes = std::array::from_fn(|i| button(MODE + i as u16, mode_name(i)));
        let english = button(ENGLISH, "EN");
        let kills_tab = button(KILLS_TAB, "");
        let stats_tab = button(STATS_TAB, "");
        let switch_design = button(STYLE, text("Стиль 3/3", "Style 3/3"));
        let site = button(SITE, text("Войти", "Sign in"));
        let season_picker = child(
            window,
            instance,
            w!("SysDateTimePick32"),
            text("Начало сезона", "Season start"),
            SEASON,
            DTS_SHORTDATEFORMAT,
        );
        let season_start = if demo {
            None
        } else {
            crate::windows::season_start()
        }
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 12, 26).unwrap());
        unsafe {
            let as_system = |d: NaiveDate| SYSTEMTIME {
                wYear: d.year() as u16,
                wMonth: d.month() as u16,
                wDay: d.day() as u16,
                ..Default::default()
            };
            let limits = [
                as_system(NaiveDate::from_ymd_opt(2016, 1, 1).unwrap()),
                as_system(NaiveDate::from_ymd_opt(2099, 12, 31).unwrap()),
            ];
            SendMessageW(
                season_picker,
                DTM_SETRANGE,
                (GDTR_MIN | GDTR_MAX) as usize,
                limits.as_ptr() as LPARAM,
            );
            SendMessageW(season_picker, DTM_SETFORMATW, 0, w!("dd.MM.yyyy") as LPARAM);
            SendMessageW(
                season_picker,
                DTM_SETSYSTEMTIME,
                GDT_VALID as usize,
                &as_system(season_start) as *const _ as LPARAM,
            );
            SetWindowTheme(season_picker, w!("DarkMode_Explorer"), ptr::null());
            SetWindowSubclass(season_picker, Some(filter_style), 1, 0);
        }
        let update_button = button(UPDATE, text("Проверить обновления", "Check for updates"));
        let auto_update_button = button(AUTO_UPDATE, text("Обновления", "Updates"));
        let manual_update_button = button(CHECK_UPDATE, text("Проверить сейчас", "Check now"));
        let extra = std::array::from_fn(|i| button(ROLE + i as u16, extra_label(i)));
        unsafe {
            for h in extra {
                SetWindowLongW(
                    h,
                    GWL_STYLE,
                    (GetWindowLongW(h, GWL_STYLE) as u32 & !WS_VISIBLE) as i32,
                );
            }
            SetWindowLongW(
                extra[7],
                GWL_STYLE,
                (GetWindowLongW(extra[7], GWL_STYLE) as u32 & !WS_TABSTOP) as i32,
            );
        }
        let home = button(HOME, text("Журнал рейдов", "Raid journal"));
        let settings = button(SETTINGS, text("⚙  Настройки", "⚙  Settings"));
        let all_days = button(ALL_DAYS, text("Все дни", "All days"));
        let profile = button(PROFILE, text("Рейтинг игроков", "Leaderboard"));
        let calendar: Vec<_> = (0..CALENDAR_DAYS)
            .map(|index| button(FIRST_DAY + index as u16, ""))
            .collect();
        unsafe {
            for (i, &day) in calendar.iter().enumerate() {
                SetWindowSubclass(day, Some(day_events), 1, i);
            }
        }
        let setting_buttons = [
            button(AUTOSTART, ""),
            button(SYNC, ""),
            button(LANGUAGE, ""),
            button(UNINSTALL, text("Удалить приложение…", "Uninstall app…")),
            button(QUIT, text("Закрыть приложение", "Quit application")),
            button(OCR, ""),
            button(COMBAT, ""),
            button(BG_CAPTURE, ""),
            button(BORDERLESS, ""),
            button(TO_TRAY, ""),
            button(NOTIFY_SAVED, ""),
            settings::volume_edit(window, instance),
            button(TEST_SOUND, ""),
            button(RESET_LAYOUT, ""),
            button(SUPPORT, ""),
            button(SHARE_POLICY, ""),
            child(window, instance, w!("STATIC"), "", SHARE_DISCLOSURE, 0),
        ];
        let history = child(
            window,
            instance,
            WC_LISTVIEWW,
            "",
            HISTORY,
            LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SHAREIMAGELISTS
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_NOCOLUMNHEADER
                | LVS_NOSORTHEADER,
        );
        let maps = child(
            window,
            instance,
            WC_LISTVIEWW,
            "",
            MAPS_LIST,
            LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_NOCOLUMNHEADER
                | LVS_SHAREIMAGELISTS,
        );
        let bars = scroll::attach(window, instance, [history, maps]);
        let controls = [
            season_picker,
            site,
            home,
            settings,
            profile,
            period,
            maps,
            all_days,
            history,
            switch_design,
        ]
        .into_iter()
        .chain(range.quick)
        .chain(range.editors)
        .chain([range.apply])
        .chain(calendar.iter().copied())
        .chain(setting_buttons)
        .chain(nav)
        .chain(modes)
        .chain(extra)
        .chain(bars)
        .chain([update_button, auto_update_button, manual_update_button])
        .chain([kills_tab, stats_tab, english]);
        if controls.clone().any(|control| control.is_null()) {
            return Err(text(
                "Не удалось создать элементы журнала.",
                "Could not create the journal controls.",
            ));
        }
        let font = font(15, 400);
        for control in controls {
            set_font(control, font);
        }
        unsafe {
            SetWindowSubclass(auto_update_button, Some(toggle_style), 1, 0);
            SetWindowLongW(
                setting_buttons[16],
                GWL_STYLE,
                GetWindowLongW(setting_buttons[16], GWL_STYLE) & !(WS_TABSTOP as i32),
            );
            SendMessageW(setting_buttons[11], EM_SETLIMITTEXT, 3, 0);
            for i in [0, 1, 5, 6, 7, 8, 9, 10] {
                SetWindowSubclass(setting_buttons[i], Some(toggle_style), 1, 0);
            }
            SetWindowTheme(period, w!("DarkMode_Explorer"), ptr::null());
            SetWindowSubclass(period, Some(filter_style), 1, 0);
            SendMessageW(period, CB_SETITEMHEIGHT, usize::MAX, px(31) as LPARAM);
        }
        for item in [
            text("30 дней", "30 days"),
            text("90 дней", "90 days"),
            text("С начала сезона", "Since season start"),
            text("7 дней", "7 days"),
            text("Сегодня", "Today"),
            text("Свой период…", "Custom range…"),
        ] {
            add_option(period, item);
        }
        unsafe {
            SendMessageW(period, CB_SETCURSEL, 0, 0);
        }
        prepare_list(
            history,
            &[
                text("Дата и время", "Date and time"),
                text("Карта", "Map"),
                text(
                    "Исход, время и перезаходы",
                    "Outcome, duration and reconnects",
                ),
            ],
        );
        prepare_list(maps, &[text("Карта", "Map"), text("Рейды", "Raids")]);
        let today = Local::now().date_naive();
        let has_arena = data.lock().is_ok_and(|app| !app.arena.is_empty());
        let (role, mut mode) = if demo {
            (0, 0)
        } else {
            crate::windows::journal_filters()
        };
        if mode == ARENA && !has_arena {
            mode = 0;
        }
        if mode == 2 {
            set_period(period, 2);
        }
        let sync = !demo && crate::sync::effective_enabled(&data);
        let ui = Self {
            has_arena,
            design: 2,
            switch_design,
            english,
            kills_tab,
            stats_tab,
            show_stats: false,

            account: "local",
            data,
            demo,
            keep_running,
            raids: vec![],
            status: String::new(),
            summary: Default::default(),
            median_seconds: None,
            kill_motion: None,
            period,
            period_label,
            regular_period: 0,
            navigation: Default::default(),
            db_revision: None,
            history_ready: false,
            season_picker,
            season_start,
            role,
            base_mode: mode,
            month: today.with_day(1).unwrap(),
            extra,
            update_button,
            auto_update_button,
            manual_update_button,
            auto_updates: demo || crate::windows::automatic_updates(),
            updates: Updates::default(),
            update_overlay: None,
            manual_check: false,
            hover: None,
            xp_animation: None,
            detail_offset: 0,
            kill_wheel: 0,
            filters: FilterMotion::default(),
            chosen: None,
            mode,
            modes,
            site,
            home,
            settings,
            all_days,
            profile,
            calendar,
            setting_buttons,
            sync,
            ocr: crate::windows::ocr_enabled(),
            combat: crate::windows::combat_enabled(),
            background: crate::windows::background_enabled(),
            borderless: crate::windows::borderless(),
            close_to_tray: crate::windows::close_to_tray(),
            notify: crate::windows::notify_enabled(),
            volume: crate::windows::notify_volume(),
            settings_open: false,
            selected_day: None,
            range,
            map_mature: [false; 3],
            calendar_start: today,
            today,
            calendar_counts: BTreeMap::new(),
            ranked_maps: Vec::new(),
            map_role: 0,
            map_stats: BTreeMap::new(),
            bars,
            history,
            entries: Vec::new(),
            detail: None,
            nav,
            fade: None,
            rowsize: row_lists(),
            maps,
            font,
            small: face(14, 400, 2),
            heading: face(17, 600, 2),
            bold: face(31, 600, 2),
            title: face(34, 600, 2),
        };
        ui.reset_volume();
        ui.setting_labels();
        Ok(ui)
    }

    fn sidebar(width: i32) -> i32 {
        if width < 880 { 0 } else { 215 }
    }
    fn content_left(width: i32) -> i32 {
        Self::sidebar(width) + 16
    }
    fn layout(&self, window: HWND) {
        self.layout_page(window, false);
    }

    fn layout_page(&self, window: HWND, resizing: bool) {
        let (width, height) = size(window);

        self.layout_journal(width, height);
        self.layout_settings(SettingsLayout::new(width, height));
        unsafe {
            let detail_width = dip(list_width_px(self.history));
            let compact = detail_width < 665;
            let list = self.rowsize[usize::from(compact)];
            if SendMessageW(self.history, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0) != list {
                SendMessageW(
                    self.history,
                    LVM_SETIMAGELIST,
                    LVSIL_SMALL as usize,
                    list as LPARAM,
                );
            }
            let history_width = list_width_px(self.history);
            let name = (history_width / 3).clamp(px(72), px(235));
            let map_width = list_width_px(self.maps);
            for (list, widths) in [
                (
                    self.history,
                    &[px(100), name, (history_width - name - px(100)).max(0)][..],
                ),
                (
                    self.maps,
                    &[(map_width - px(38)).max(0), map_width.min(px(38))][..],
                ),
            ] {
                for (index, &width) in widths.iter().enumerate() {
                    if SendMessageW(list, LVM_GETCOLUMNWIDTH, index, 0) != width as isize {
                        SendMessageW(list, LVM_SETCOLUMNWIDTH, index, width as LPARAM);
                    }
                }
            }
            InvalidateRect(window, ptr::null(), 0);
        }
        self.show_page_impl(!resizing);
        if !resizing {
            unsafe {
                RedrawWindow(
                    window,
                    ptr::null(),
                    ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
    }

    fn day_at(&self, index: usize) -> NaiveDate {
        self.calendar_start + Days::new(index as u64)
    }

    fn settings_page(&mut self, window: HWND, open: bool) {
        self.settings_open = open;
        if open {
            self.show_page();
        } else {
            self.filter(window);
        }
        unsafe {
            focus_control(if open {
                self.setting_buttons[0]
            } else if self.detail.is_some() {
                self.nav[0]
            } else {
                self.settings
            });
            RedrawWindow(
                window,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
    }

    fn show_page(&self) {
        self.show_page_impl(true);
    }

    fn show_page_impl(&self, force: bool) {
        unsafe {
            // Hidden features must not receive native focus or clicks (including
            // programmatic BM_CLICK); WM_COMMAND has its own independent guard.
            for control in [self.site, self.profile] {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    control,
                    i32::from(crate::windows::APP_SERVICES_ENABLED),
                );
            }
            ShowWindow(
                self.site,
                if crate::windows::APP_SERVICES_ENABLED {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
            for control in [self.auto_update_button, self.manual_update_button] {
                ShowWindow(
                    control,
                    if self.settings_open {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            ShowWindow(
                self.season_picker,
                if self.settings_open {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                self.nav[0],
                i32::from(self.has_raid_tab()),
            );
            if force {
                for button in [self.home, self.nav[0], self.settings] {
                    InvalidateRect(button, ptr::null(), 0);
                }
            }
        }
        unsafe {
            ShowWindow(
                self.switch_design,
                if self.demo && self.settings_open {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
        self.stats_tab_label(force);
        unsafe {
            ShowWindow(
                self.english,
                if self.settings_open {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
            for tab in [self.kills_tab, self.stats_tab] {
                ShowWindow(
                    tab,
                    if !self.settings_open
                        && self
                            .position()
                            .is_some_and(|p| self.raids[self.entries[p]].arena.is_none())
                    {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
                if force {
                    InvalidateRect(tab, ptr::null(), 0);
                }
            }
        }
        let calendar_focus = self
            .selected_day
            .or_else(|| {
                self.calendar_counts
                    .keys()
                    .rev()
                    .find(|d| d.month() == self.month.month())
                    .copied()
            })
            .unwrap_or(self.today);
        self.extra_visibility(force);
        self.range_visibility(force);
        layout_caption(self.home, text("Журнал", "Journal"), force);
        layout_caption(self.nav[0], text("Рейд", "Raid"), force);
        unsafe {
            let showing = self.detail.is_some() && !self.settings_open;
            for control in self.modes {
                ShowWindow(
                    control,
                    if showing
                        || self.settings_open
                        || (control == self.modes[ARENA] && !self.has_arena)
                    {
                        SW_HIDE
                    } else {
                        SW_SHOWNA
                    },
                );
            }
            for (index, control) in self.nav.into_iter().enumerate() {
                ShowWindow(
                    control,
                    if showing || index == 0 {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            for control in [
                self.profile,
                self.period,
                self.maps,
                self.all_days,
                self.history,
            ] {
                ShowWindow(
                    control,
                    if self.settings_open
                        || showing
                        || (control == self.period && self.range.editing)
                        || (control == self.maps && size(self.maps).0 < 50)
                        || (control == self.profile
                            && (!crate::windows::APP_SERVICES_ENABLED || !self.sync || self.demo))
                        || (control == self.history && self.entries.is_empty())
                        || (control == self.all_days && self.selected_day.is_none())
                    {
                        SW_HIDE
                    } else {
                        SW_SHOWNA
                    },
                );
            }
            for (index, &control) in self.calendar.iter().enumerate() {
                let day = self.day_at(index);
                let visible = !self.settings_open && !showing && day.month() == self.month.month();
                let style = GetWindowLongW(control, GWL_STYLE) as u32;
                if visible != (style & WS_VISIBLE != 0) {
                    ShowWindow(control, if visible { SW_SHOWNA } else { SW_HIDE });
                }
                if (day == calendar_focus) != (style & WS_TABSTOP != 0) {
                    let current = GetWindowLongW(control, GWL_STYLE) as u32;
                    SetWindowLongW(control, GWL_STYLE, (current ^ WS_TABSTOP) as i32);
                }
            }
            for control in self.setting_buttons {
                ShowWindow(
                    control,
                    if self.settings_open && !(self.demo && control == self.setting_buttons[3]) {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
        }
        scroll::sync(self.history, self.bars[0]);
        scroll::sync(self.maps, self.bars[1]);
    }

    fn sharing_save_error(&self, window: HWND) {
        show_message(
            window,
            text(
                "Не удалось изменить настройку. Проверьте состояние обмена.",
                "Couldn't change this setting. Check sharing status.",
            ),
            MB_ICONERROR,
        );
    }
    fn leaderboard(&self, window: HWND) {
        crate::ranking::show(window, self.mode, self.chosen.clone(), self.data.clone())
    }
    fn update_sync_hint(&self) {
        let h = self.setting_buttons[1];
        unsafe {
            SetWindowLongPtrW(
                h,
                GWLP_USERDATA,
                if self.demo {
                    1
                } else if !self.sync {
                    2
                } else {
                    match self.account {
                        "auth" => 3,
                        "ok" => 4,
                        "waiting" => 5,
                        "unavailable" => 6,
                        "error" => 7,
                        "partial" => 8,
                        "expired" => 9,
                        "limited" => 10,
                        _ => 0,
                    }
                },
            );
            InvalidateRect(h, ptr::null(), 0);
        }
    }
    fn stats_tab_label(&self, force: bool) {
        layout_caption(self.kills_tab, text("Убийства", "Kills"), force);
        layout_caption(
            self.stats_tab,
            text("Статистика и опыт", "Stats and XP"),
            force,
        );
    }
    fn setting_labels(&self) {
        self.update_sync_hint();
        set_caption(self.auto_update_button, text("Обновления", "Updates"));
        unsafe {
            SendMessageW(
                self.auto_update_button,
                BM_SETCHECK,
                self.auto_updates as usize,
                0,
            );
            InvalidateRect(self.auto_update_button, ptr::null(), 0);
        }
        self.update_label();
        for (i, title, on) in [
            (
                9,
                text("Скрывать в трей", "Hide to tray"),
                self.close_to_tray,
            ),
            (10, text("Звук автоскрина", "Capture sound"), self.notify),
            (
                0,
                text("Автозапуск", "Automatic startup"),
                self.keep_running,
            ),
            (
                1,
                text(
                    "Делиться статистикой рейдов и активности",
                    "Share raid and activity statistics",
                ),
                self.sync,
            ),
            (
                6,
                text("Убийства и статистика рейда", "Kills and raid statistics"),
                self.combat,
            ),
            (
                7,
                text("Захват после Alt+Tab", "Capture after Alt+Tab"),
                self.background,
            ),
            (
                8,
                text("Скрыть жёлтую рамку", "Hide yellow border"),
                self.borderless,
            ),
            (
                5,
                text("Распознавание исхода рейда", "Raid result recognition"),
                self.ocr,
            ),
        ] {
            let h = self.setting_buttons[i];
            set_caption(h, title);
            unsafe {
                SendMessageW(h, BM_SETCHECK, on as usize, 0);
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        set_caption(self.setting_buttons[12], text("Тест", "Test"));
        set_caption(
            self.setting_buttons[13],
            text("Сброс калибровки", "Reset calibration"),
        );
        set_caption(self.setting_buttons[14], text("Диагностика", "Diagnostics"));
        set_caption(
            self.setting_buttons[15],
            text("Приватность…", "Privacy notice…"),
        );
        set_caption(
            self.setting_buttons[16],
            text(
                "Временный ID установки\r\nАктивность ежедневно, и без рейдов",
                "Temporary installation ID\r\nDaily activity, even without raids",
            ),
        );
        set_font(self.setting_buttons[16], self.small);
        unsafe {
            let label = GetDlgItem(GetParent(self.setting_buttons[11]), VOLUME_LABEL as i32);
            set_caption(
                label,
                text("Громкость автоскрина, 5–100%", "Capture volume, 5–100%"),
            );
        }
        set_caption(self.setting_buttons[2], "RU");
        set_caption(self.english, "EN");
    }

    fn select_day(&mut self, window: HWND, index: i32) {
        let Some(&control) = self.calendar.get(index as usize) else {
            return;
        };
        if unsafe {
            IsWindowVisible(control) == 0
                || windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(control) == 0
        } {
            return;
        }

        let day = self.day_at(index as usize);
        let anchor = if shift_down() {
            self.range.anchor.or(self.selected_day).unwrap_or(day)
        } else {
            day
        };
        self.choose_dates(window, anchor, day);
        unsafe { focus_control(control) };
    }

    fn change_language(&mut self, window: HWND) {
        let english = text("ru", "en") == "ru";
        if !self.is_demo() && !crate::windows::save_language(english) {
            show_message(
                window,
                text("Не удалось сохранить язык.", "Could not save the language."),
                MB_ICONERROR,
            );
            return;
        }
        crate::windows::set_english(english);
        unsafe {
            InvalidateRect(self.maps, ptr::null(), 0);
        }
        set_caption(self.period_label, text("Период", "Period"));

        self.update_label();
        if !self.demo {
            update_tray();
        }
        for (control, title) in [
            (
                window,
                text("Tarkov Stats — Мои рейды", "Tarkov Stats — My raids"),
            ),
            (self.home, text("Журнал", "Journal")),
            (self.settings, text("⚙  Настройки", "⚙  Settings")),
            (self.profile, text("Рейтинг игроков", "Leaderboard")),
            (self.nav[0], text("Рейд", "Raid")),
            (self.nav[1], text("←  Новее", "←  Newer")),
            (self.nav[2], text("Старее  →", "Older  →")),
            (self.all_days, text("Все дни", "All days")),
            (
                self.setting_buttons[3],
                text("Удалить приложение…", "Uninstall app…"),
            ),
            (
                self.setting_buttons[4],
                text("Закрыть приложение", "Quit application"),
            ),
        ] {
            set_caption(control, title);
        }
        for (control, default, options) in [(
            self.period,
            1,
            vec![
                text("30 дней", "30 days"),
                text("90 дней", "90 days"),
                text("С начала сезона", "Since season start"),
                text("7 дней", "7 days"),
                text("Сегодня", "Today"),
                text("Свой период…", "Custom range…"),
            ],
        )] {
            unsafe {
                let selected = SendMessageW(control, CB_GETCURSEL, 0, 0);
                SendMessageW(control, CB_RESETCONTENT, 0, 0);
                for caption in options {
                    add_option(control, caption);
                }
                SendMessageW(
                    control,
                    CB_SETCURSEL,
                    usize::try_from(selected).unwrap_or(default),
                    0,
                );
            }
        }
        set_caption(
            self.switch_design,
            &format!("{} {}/3", text("Стиль", "Style"), self.design + 1),
        );
        set_caption(self.modes[0], mode_name(0));
        self.setting_labels();
        self.refresh(window);
        self.filter(window);
    }

    fn is_demo(&self) -> bool {
        self.demo
    }

    fn refresh(&mut self, window: HWND) {
        if crate::windows::APP_SERVICES_ENABLED && !self.demo {
            let auth_label = crate::app_auth::label();
            let mut current = [0u16; 64];
            let n = unsafe { GetWindowTextW(self.site, current.as_mut_ptr(), current.len() as i32) }
                .max(0) as usize;
            if String::from_utf16_lossy(&current[..n]) != auth_label {
                self.account_layout(size(window).0, &auth_label, true);
            }
        }
        let snapshot = match self.data.try_lock() {
            Ok(app) => Some(app),
            // Preserve the last confirmed state while the scanner briefly owns the DB.
            Err(std::sync::TryLockError::WouldBlock) => return,
            Err(std::sync::TryLockError::Poisoned(_)) => None,
        }
        .and_then(|app| {
            let status = if app.state == "preview" {
                text("Предпросмотр · только чтение", "Read-only preview")
            } else if app.demo {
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
                        "Сайт не подтвердил ключ этой установки",
                        "The website did not accept this installation’s key",
                    ),
                    (_, "unavailable") => text(
                        "Сайт пока не принимает журнал",
                        "The website does not accept uploads yet",
                    ),
                    (_, "error") => text(
                        "Ошибка синхронизации, записи сохранены",
                        "Sync failed. Records were saved.",
                    ),
                    (_, "partial") => text(
                        "Некоторые сведения остались только на ПК",
                        "Some data stayed on this PC",
                    ),
                    (_, "expired") => text(
                        "Некоторые записи не приняты и остались на ПК",
                        "Some records were not accepted and stayed on this PC",
                    ),
                    (_, "off") => "",
                    (_, "local") => "",
                    (_, "waiting") => text("Подключение не проверено", "Connection not verified"),
                    (_, "limited") => text(
                        "Приём ограничен, данные сохранены",
                        "Intake limited; records saved",
                    ),
                    _ => text("Синхронизация включена", "Sync enabled"),
                }
            };
            // Arena is loaded once at startup. Track both local and external SQLite writes.
            let revision = journal_revision(&app.db).ok();
            let raids = if revision.is_some() && self.db_revision == revision {
                None
            } else {
                let mut raids = rows(&app.db, false).ok()?;
                for role in 0..3 {
                    self.map_mature[role] |= enough_maps(&raids, role);
                }
                raids.extend_from_slice(&app.arena);
                Some(raids)
            };
            Some((
                status,
                raids,
                app.sync,
                revision,
                revision.is_some() && app.state == "ready",
            ))
        });
        let ready = snapshot.as_ref().is_some_and(|s| s.4);
        if ready != self.history_ready {
            self.history_ready = ready;
            unsafe { InvalidateRect(window, ptr::null(), 0) };
        }
        if let Some((status, raids, account, revision, _)) = snapshot {
            if self.account != account {
                self.account = account;
                self.update_sync_hint();
            }
            if self.status != status {
                if status == text("Предпросмотр · только чтение", "Read-only preview")
                {
                    set_caption(
                        window,
                        text("Tarkov Stats — Предпросмотр", "Tarkov Stats — Preview"),
                    );
                }
                self.status = status.into();
                unsafe { InvalidateRect(window, ptr::null(), 0) };
            }
            self.db_revision = revision;
            if let Some(raids) = raids.filter(|raids| *raids != self.raids) {
                self.raids = raids;
                self.filter(window);
            } else if self.today != Local::now().date_naive() {
                self.filter(window);
            }
        }
    }

    fn metric(&self, s: Stats) -> String {
        if self.mode == ARENA {
            if s.raids == 0 {
                "—".into()
            } else {
                s.deaths.to_string()
            }
        } else {
            s.rate()
        }
    }
    fn metric_label(&self, short: bool) -> &'static str {
        if self.mode == ARENA {
            text("Смерти", "Deaths")
        } else if short {
            text("Выжили", "Survival")
        } else {
            text("Выживаемость", "Survival")
        }
    }
    fn games(&self) -> &'static str {
        if self.mode == ARENA {
            text("Матчи", "Matches")
        } else {
            text("Рейды", "Raids")
        }
    }
    fn filter(&mut self, window: HWND) {
        let selected_period = unsafe { SendMessageW(self.period, CB_GETCURSEL, 0, 0) };
        self.navigation.period = selected_period.max(0) as usize;
        self.today = Local::now().date_naive();
        let cutoff = self.cutoff(selected_period);
        let earliest = self.calendar_floor();
        let (first_day, end) = self.custom_span().unwrap_or((cutoff, self.today));
        self.month = self.month.clamp(
            earliest.with_day(1).unwrap(),
            self.today.with_day(1).unwrap(),
        );
        self.hover = None;

        self.calendar_counts.clear();
        self.map_stats.clear();
        let mut pmc = BTreeMap::new();
        self.summary = Default::default();
        let mut lengths = Vec::new();
        scroll::cancel_history(self.history);
        let top = unsafe { SendMessageW(self.maps, LVM_GETTOPINDEX, 0, 0) } as usize;
        self.entries.clear();
        for (raid_index, raid) in self.raids.iter().enumerate() {
            let Ok(start) = DateTime::parse_from_rfc3339(&raid.started_at) else {
                continue;
            };
            let local = start.with_timezone(&Local);
            let day = local.date_naive();
            let selected = (first_day..=end).contains(&day);
            if !(earliest..=self.today).contains(&day)
                || (self.mode == ARENA) != raid.arena.is_some()
                || (self.mode != 0 && raid.mode.as_deref() != Some(MODES[self.mode]))
            {
                continue;
            }
            if self.role == 2
                && self.mode != ARENA
                && raid.role.as_deref() == Some("pmc")
                && selected
            {
                *pmc.entry(raid.map.clone()).or_insert(0u32) += 1;
            }
            if !self.role_matches(raid) {
                continue;
            }
            if selected {
                self.map_stats
                    .entry(raid.map.clone())
                    .or_default()
                    .add(raid, None);
            }
            if self.chosen.as_ref().is_some_and(|map| &raid.map != map) {
                continue;
            }
            let length = duration(raid);
            self.calendar_counts
                .entry(day)
                .or_default()
                .add(raid, length);
            if !selected {
                continue;
            }
            self.summary[0].add(raid, length);
            lengths.extend(length);
            if day >= self.today - Days::new(6) {
                self.summary[1].add(raid, length);
            }
            if day == self.today {
                self.summary[2].add(raid, length);
            }
            self.entries.push(raid_index);
        }
        self.median_seconds = median_duration(&mut lengths);
        // Keep the native control visible. Supply text on demand, even to
        // accessibility clients, instead of replacing every row on each filter.
        unsafe {
            SendMessageW(
                self.history,
                LVM_SETITEMCOUNT,
                self.entries.len(),
                LVSICF_NOINVALIDATEALL as LPARAM,
            );
            InvalidateRect(self.history, ptr::null(), 0);
            InvalidateRect(self.period, ptr::null(), 0);
        }
        let mut maps = rank_maps(&self.map_stats, self.mode, self.map_mature[self.role]);
        if self.role == 2 && self.mode != ARENA {
            scav_order(&mut maps, &pmc);
        }
        if self
            .chosen
            .as_ref()
            .is_some_and(|slug| !maps.iter().any(|(m, _)| m == slug))
        {
            self.chosen = None;
            self.filter(window);
            return;
        }
        let changed = self.ranked_maps != maps;
        let switched = self.map_role != self.role;
        self.map_role = self.role;
        let anchor = if switched || top == 0 {
            0
        } else {
            map_anchor(&self.ranked_maps, top, &maps)
        };
        let resized = maps.len() != self.ranked_maps.len();
        if changed {
            self.ranked_maps = maps;
        }
        if switched || changed {
            unsafe {
                if resized {
                    SendMessageW(
                        self.maps,
                        LVM_SETITEMCOUNT,
                        self.ranked_maps.len(),
                        (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as LPARAM,
                    );
                }
                if (switched || resized || anchor != top) && !self.ranked_maps.is_empty() {
                    scroll::restore_top(self.maps, self.bars[1], anchor);
                }
            }
        }
        // The small catalogue's outcome colors may change even if the same maps
        // have the same raid counts (a date change or newly recognized outcome).
        unsafe { InvalidateRect(self.maps, ptr::null(), 0) };
        if self.selected_day.is_none() {
            self.range.anchor = None;
        }
        self.update_filter_motion(window);
        self.calendar_start =
            self.month - Days::new(self.month.weekday().num_days_from_monday().into());
        for (index, &control) in self.calendar.iter().enumerate() {
            let day = self.day_at(index);
            let stat = self.calendar_counts.get(&day).copied().unwrap_or_default();
            set_caption(
                control,
                &format!(
                    "{} · {} {} · {} {}",
                    day.format("%d.%m.%Y"),
                    self.metric_label(false),
                    self.metric(stat),
                    self.games(),
                    stat.raids
                ),
            );
            unsafe {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    control,
                    i32::from(day <= self.today && day >= earliest),
                );
                InvalidateRect(control, ptr::null(), 0);
            }
        }
        if self.position().is_none() {
            self.detail = None;
        }
        self.show_page();
        unsafe {
            InvalidateRect(window, ptr::null(), 0);
            for &ctrl in self
                .extra
                .iter()
                .chain(&self.modes)
                .chain([&self.home, &self.profile])
            {
                InvalidateRect(ctrl, ptr::null(), 0);
            }
        }
    }

    fn list_text(&self, item: &mut LVITEMW, maps: bool) {
        if item.mask & LVIF_TEXT == 0 || item.cchTextMax < 1 || item.pszText.is_null() {
            return;
        }
        let value = if maps {
            let Some((slug, n)) = self.ranked_maps.get(item.iItem as usize) else {
                return;
            };
            if item.iSubItem == 0 {
                label(slug).to_owned()
            } else {
                n.to_string()
            }
        } else {
            let Some(&ri) = self.entries.get(item.iItem as usize) else {
                return;
            };
            let raid = &self.raids[ri];
            match item.iSubItem {
                0 => DateTime::parse_from_rfc3339(&raid.started_at)
                    .map(|d| {
                        d.with_timezone(&Local)
                            .format(text("%d.%m  %H:%M", "%b %d  %H:%M"))
                            .to_string()
                    })
                    .unwrap_or_default(),
                1 => label(&raid.map).to_string(),
                _ => {
                    let mut details = if let Some(m) = &raid.arena {
                        format!(
                            "{}: {} · {}: {}",
                            text("Смерти", "Deaths"),
                            m.deaths,
                            text("Время", "Time"),
                            duration_label(raid)
                        )
                    } else {
                        format!("{} · {}", result_label(raid), duration_label(raid))
                    };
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
                    if raid.arena.is_none() {
                        details.push_str(&format!(
                            " · {} · {} {}",
                            role_label(raid),
                            text("Убийства", "Kills"),
                            kill_count(raid)
                        ));
                    }
                    details
                }
            }
        };
        let buf = unsafe { std::slice::from_raw_parts_mut(item.pszText, item.cchTextMax as usize) };
        let mut n = 0;
        for v in value.encode_utf16().take(buf.len() - 1) {
            buf[n] = v;
            n += 1;
        }
        buf[n] = 0;
    }

    fn message(&mut self, window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if message == update::UPDATE_FINISHED {
            self.poll_update(window);
            return Some(0);
        }
        if message == update::UPDATE_PROGRESS {
            self.refresh_update_overlay(window);
            return Some(0);
        }
        if let Some(overlay) = self.update_overlay.as_mut() {
            match message {
                WM_WINDOWPOSCHANGED | WM_SIZE => overlay.layout(),
                WM_COMMAND | WM_APPCOMMAND | SHOW_JOURNAL | WM_CLOSE | DAY_COMMIT | WM_NOTIFY => {
                    return Some(0);
                }
                _ => {}
            }
        }
        if message == WM_APPCOMMAND {
            let command = (lp >> 16) & 0xfff;
            if matches!(command, 1 | 2) {
                self.navigate(window, command == 2);
                return Some(1);
            }
        }
        if message == WM_COMMAND
            || message == DAY_COMMIT
            || (message == WM_NOTIFY
                && lp != 0
                && matches!(
                    unsafe { (*(lp as *const NMHDR)).code },
                    NM_CLICK | NM_RETURN
                ))
        {
            let returning = message == WM_COMMAND
                && (matches!(wp as u16, BACK | 2) || (wp as u16 == SETTINGS && self.settings_open));
            return self.track_change(returning, |j| j.dispatch_message(window, message, wp, lp));
        }
        self.dispatch_message(window, message, wp, lp)
    }
    fn dispatch_message(
        &mut self,
        window: HWND,
        message: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> Option<LRESULT> {
        unsafe {
            match message {
                WM_SIZE => {
                    if wp as u32 != SIZE_MINIMIZED {
                        let (w, h) = size(window);
                        self.stop_kills(window);
                        self.detail_offset = self.detail_offset.min(self.last_offset(w, h));
                        self.layout_page(window, true);
                    }
                }
                WM_PAINT => self.paint(window),
                WM_MOUSEWHEEL
                    if self.detail.is_some() && !self.settings_open && !self.show_stats =>
                {
                    let mut pt = POINT {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    };
                    ScreenToClient(window, &mut pt);
                    let (w, h) = size(window);
                    let edge = ((w - 880) / 2).max(16);
                    if (edge..w - edge).contains(&dip(pt.x)) && (345..h).contains(&dip(pt.y)) {
                        self.scroll_kills(window, w, h, (wp >> 16) as i16 as i32);
                    }
                    return Some(0);
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL if self.detail.is_some() => return Some(0),
                DAY_BEGIN | DAY_MOVE | DAY_COMMIT | DAY_ABORT => {
                    self.pointer_day(window, message, wp);
                    return Some(0);
                }
                DAY_TIP if self.range.drag.is_some() => return Some(0),
                DAY_TIP => self.day_tip(window, wp, lp != 0),
                WM_TIMER if wp == KILL_TIMER => self.tick_kills(window),
                WM_TIMER if wp == FILTER_TIMER => self.tick_filters(window),
                WM_TIMER if wp == 4 => self.tick(window),
                WM_TIMER if wp == FADE => {
                    if let Some((start, hiding)) = self.fade {
                        let t = (start.elapsed().as_secs_f32() / 0.14).min(1.0);
                        let alpha = if hiding {
                            1. - t * t
                        } else {
                            1. - (1. - t).powi(3)
                        };
                        SetLayeredWindowAttributes(window, 0, (alpha * 255.) as u8, LWA_ALPHA);
                        if t >= 1. {
                            self.fade = None;
                            KillTimer(window, FADE);
                            if hiding {
                                ShowWindow(window, SW_HIDE);
                            }
                            let flags = GetWindowLongW(window, GWL_EXSTYLE);
                            SetWindowLongW(window, GWL_EXSTYLE, flags & !(WS_EX_LAYERED as i32));
                            if hiding && (self.demo || !self.close_to_tray) {
                                DestroyWindow(window);
                            }
                        }
                    }
                }
                WM_TIMER => {
                    self.poll_update(window);
                    if self.update_overlay.is_none() && IsWindowVisible(window) != 0 {
                        self.refresh(window);
                    }
                }
                SHOW_JOURNAL => {
                    if IsWindowVisible(window) == 0 || self.fade.is_some() {
                        self.fade_window(window, false);
                    }
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                    self.refresh(window);
                    focus_control(if self.detail.is_some() {
                        self.nav[0]
                    } else if self.settings_open {
                        self.home
                    } else {
                        self.period
                    });
                    queue_border_prompt(window);
                }
                WM_LBUTTONDOWN if GetFocus() == self.setting_buttons[11] => {
                    self.commit_volume(window);
                    native_focus(window);
                    InvalidateRect(window, ptr::null(), 0);
                }
                WM_CLOSE => {
                    if self.settings_open {
                        self.commit_volume(window);
                    }
                    if IsWindowVisible(window) != 0
                        && IsIconic(window) == 0
                        && self.fade_window(window, true)
                    {
                        return Some(0);
                    }
                    if self.close_to_tray && !self.demo {
                        ShowWindow(window, SW_HIDE);
                    } else {
                        DestroyWindow(window);
                    }
                }
                WM_COMMAND => match (wp as u16, (wp >> 16) as u16) {
                    (UPDATE | CHECK_UPDATE, 0) => self.request_update(window),
                    (AUTO_UPDATE, 0) => {
                        if self.demo || crate::windows::save_automatic_updates(!self.auto_updates) {
                            self.auto_updates = !self.auto_updates;
                            self.setting_labels();
                        } else {
                            show_message(
                                window,
                                text(
                                    "Не удалось сохранить настройку обновлений.",
                                    "Could not save the update setting.",
                                ),
                                MB_ICONERROR,
                            );
                        }
                    }
                    (id, 0) if (ROLE..=KNEXT).contains(&id) => self.extra_command(window, id),
                    (BACK, 0) | (2, 0) if self.settings_open || self.detail.is_some() => {
                        if self.settings_open {
                            self.settings_page(window, false);
                        } else {
                            self.back(window);
                        }
                    }
                    (PREV | NEXT, 0) => {
                        if let Some(i) = self.position() {
                            let j = if wp as u16 == PREV {
                                i.saturating_sub(1)
                            } else {
                                (i + 1).min(self.entries.len() - 1)
                            };
                            if i != j {
                                self.open_raid(window, j);
                            }
                        }
                    }
                    (id, 0) if (MODE..MODE + 5).contains(&id) => {
                        let mode = (id - MODE) as usize;
                        if self.mode != mode || self.base_mode != mode {
                            let current = SendMessageW(self.period, CB_GETCURSEL, 0, 0) as usize;
                            if mode == 2 && self.base_mode != 2 {
                                self.regular_period = current;
                                set_period(self.period, 2);
                            } else if self.base_mode == 2 && mode != 2 {
                                set_period(self.period, self.regular_period);
                            }
                            self.base_mode = mode;
                            if !self.demo {
                                crate::windows::save_journal_filters(self.role, mode);
                            }
                            self.month = self.today.with_day(1).unwrap();
                            self.chosen = None;
                            self.selected_day = None;
                            self.range.anchor = None;
                            self.range.editing = false;
                            self.mode = self.base_mode;
                            self.filter(window);
                            for h in self.modes {
                                InvalidateRect(h, ptr::null(), 0);
                            }
                        }
                    }
                    (STYLE, 0) if self.demo => {
                        self.design = (self.design + 1) % 3;
                        let v = self.design;
                        set_caption(
                            self.switch_design,
                            &format!("{} {}/3", text("Стиль", "Style"), v + 1),
                        );
                        for (slot, h, weight) in [
                            (&mut self.heading, [16, 17, 17][v], 600),
                            (&mut self.bold, [26, 30, 31][v], 600),
                            (&mut self.title, [30, 32, 34][v], 600),
                            (&mut self.small, [14, 14, 14][v], 400),
                        ] {
                            render::clear_fonts();
                            let f = face(h, weight, v);
                            if !f.is_null() {
                                DeleteObject(std::mem::replace(slot, f));
                            }
                        }
                        self.layout(window);
                        RedrawWindow(
                            window,
                            ptr::null(),
                            ptr::null_mut(),
                            RDW_INVALIDATE | RDW_ALLCHILDREN,
                        );
                    }
                    (APPLY_RANGE, 0) => self.apply_range(window),
                    (id, 0) if (QUICK..QUICK + 4).contains(&id) => {
                        self.range.editing = false;
                        set_period(self.period, [4, 3, 0, 2][(id - QUICK) as usize]);
                        self.selected_day = None;
                        self.range.anchor = None;
                        self.mode = self.base_mode;
                        self.month = self.today.with_day(1).unwrap();
                        self.filter(window);
                    }
                    (PERIOD, code) if code == CBN_SELCHANGE as u16 => {
                        if SendMessageW(self.period, CB_GETCURSEL, 0, 0) == 5 {
                            set_period(self.period, self.navigation.period);
                            self.edit_range();
                            return Some(0);
                        }
                        self.month = self.today.with_day(1).unwrap();
                        self.selected_day = None;
                        self.range.anchor = None;
                        self.range.editing = false;
                        self.mode = self.base_mode;
                        self.chosen = None;
                        self.filter(window);
                    }
                    (QUIT, 0) => {
                        DestroyWindow(window);
                    }
                    (SITE | PROFILE, _) if !crate::windows::APP_SERVICES_ENABLED => {
                        return Some(0);
                    }
                    (SITE, 0) if !self.demo => crate::app_auth::show(window),
                    (PROFILE, 0) if self.sync && !self.demo => self.leaderboard(window),
                    (RAID_TAB, 0) => self.switch_tab(window, true),
                    (HOME, 0) if self.settings_open || self.detail.is_some() => {
                        self.switch_tab(window, false);
                        focus_control(self.home);
                    }
                    (SETTINGS, 0) => self.settings_page(window, !self.settings_open),
                    (HOME, 0) => {
                        if !self.settings_open
                            && self.detail.is_none()
                            && self.chosen.is_none()
                            && self.selected_day.is_none()
                        {
                            if !self.entries.is_empty() {
                                scroll::cancel_history(self.history);
                                SendMessageW(self.history, LVM_ENSUREVISIBLE, 0, 0);
                                focus_control(self.home);
                                InvalidateRect(self.history, ptr::null(), 0);
                            }
                            return Some(0);
                        }
                        self.detail = None;
                        self.chosen = None;
                        self.selected_day = None;
                        self.range.anchor = None;
                        self.range.editing = false;
                        self.mode = self.base_mode;
                        self.settings_open = false;
                        self.filter(window);
                        focus_control(self.home);
                    }
                    (ALL_DAYS, 0) => {
                        self.selected_day = None;
                        self.range.anchor = None;
                        self.range.editing = false;
                        self.mode = self.base_mode;
                        self.filter(window);
                    }
                    (AUTOSTART, 0) => {
                        if self.demo || crate::windows::save_autostart(!self.keep_running) {
                            self.keep_running = !self.keep_running;
                            self.setting_labels();
                        } else {
                            show_message(
                                window,
                                text(
                                    "Не удалось сохранить автозапуск.",
                                    "Could not save the startup setting.",
                                ),
                                MB_ICONERROR,
                            );
                        }
                    }
                    (SHARE_POLICY, 0) if self.settings_open => {
                        settings::show_privacy(self.data.clone(), window);
                        if !self.demo {
                            self.sync = crate::sync::effective_enabled(&self.data);
                            self.setting_labels();
                            self.show_page();
                        }
                    }
                    (SYNC, 0)
                        if self.settings_open && IsWindowVisible(self.setting_buttons[1]) != 0 =>
                    {
                        if self.demo
                            || (if self.sync {
                                crate::sync::disable(&self.data)
                            } else {
                                crate::sync::enable(&self.data)
                            })
                        {
                            self.sync = !self.sync;
                            self.setting_labels();
                            self.show_page();
                        } else {
                            self.sync = crate::sync::effective_enabled(&self.data);
                            self.setting_labels();
                            self.show_page();
                            self.sharing_save_error(window);
                        }
                    }
                    (LANGUAGE | ENGLISH, 0) => {
                        if (wp as u16 == ENGLISH) != (text("ru", "en") == "en") {
                            self.change_language(window);
                        }
                    }
                    (KILLS_TAB | STATS_TAB, 0) if self.detail.is_some() => {
                        self.show_stats = wp as u16 == STATS_TAB;
                        self.detail_offset = 0;
                        self.stop_kills(window);
                        self.show_page();
                        InvalidateRect(window, ptr::null(), 0);
                    }
                    (VOLUME, code) => {
                        if code == EN_SETFOCUS as u16 {
                            PostMessageW(self.setting_buttons[11], EM_SETSEL, 0, -1);
                        } else if code == EN_KILLFOCUS as u16 {
                            self.commit_volume(window);
                        } else {
                            return Some(0);
                        }
                        InvalidateRect(window, ptr::null(), 0);
                    }
                    (TEST_SOUND, 0) => {
                        self.commit_volume(window);
                        crate::chime::play(self.volume);
                    }
                    (TO_TRAY | NOTIFY_SAVED, 0) => {
                        let ok = match wp as u16 {
                            TO_TRAY => {
                                let ok = self.demo
                                    || crate::windows::save_close_to_tray(!self.close_to_tray);
                                if ok {
                                    self.close_to_tray = !self.close_to_tray;
                                }
                                ok
                            }
                            _ => {
                                let ok = self.demo || crate::windows::save_notify(!self.notify);
                                if ok {
                                    self.notify = !self.notify;
                                }
                                ok
                            }
                        };
                        if !ok {
                            show_message(
                                window,
                                text("Не удалось сохранить настройку", "Could not save setting"),
                                MB_ICONERROR,
                            );
                        }
                        self.setting_labels();
                    }
                    (COMBAT | BG_CAPTURE | BORDERLESS, 0) => {
                        let id = wp as u16;
                        if !self.demo
                            && ((id == BG_CAPTURE && !self.background)
                                || (id == COMBAT && !self.combat))
                        {
                            let msg = if id == BG_CAPTURE {
                                text(
                                    "После рейда читать только окно Tarkov до 90 секунд, даже когда активно другое окно?",
                                    "Read only the Tarkov window for up to 90 seconds after raids, even while another window is active?",
                                )
                            } else {
                                text(
                                    "Распознавать список убийств и статистику после рейда? Имена и снимки остаются на ПК. Обмен показателями включается отдельно.",
                                    "Read kills and stats after raids? Names and screenshots stay on this PC. Sharing metrics is a separate choice.",
                                )
                            };
                            if show_message(
                                window,
                                msg,
                                MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION,
                            ) != IDYES
                            {
                                return Some(0);
                            }
                        }
                        let ok = match id {
                            COMBAT => self.demo || crate::windows::save_combat(!self.combat),
                            BG_CAPTURE => {
                                self.demo || crate::windows::save_background(!self.background)
                            }
                            BORDERLESS => {
                                if !self.demo
                                    && !self.borderless
                                    && !crate::windows::request_borderless(window)
                                {
                                    return Some(0);
                                }
                                self.demo || crate::windows::save_borderless(!self.borderless)
                            }
                            _ => false,
                        };
                        if ok {
                            match id {
                                COMBAT => self.combat = !self.combat,
                                BG_CAPTURE => self.background = !self.background,
                                BORDERLESS => self.borderless = !self.borderless,
                                _ => {}
                            }
                        } else {
                            show_message(
                                window,
                                text("Не удалось сохранить настройку", "Could not save setting"),
                                MB_ICONERROR,
                            );
                        }
                        self.setting_labels();
                    }
                    (SUPPORT, 0) => support::show(self, window),
                    (RESET_LAYOUT, 0) => {
                        if show_message(
                            window,
                            text(
                                "Сбросить калибровку распознавания?\n\nДелайте это, только если OCR часто или сильно ошибается. После следующего рейда приложение заново определит расположение полей. История сохранится.",
                                "Reset recognition calibration?\n\nOnly reset if OCR makes frequent or significant errors. The next raid will recalibrate the layout. Your journal will be kept.",
                            ),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                        ) != IDYES
                        {
                            return Some(0);
                        }
                        if self.demo || crate::outcomes::reset_calibration() {
                            show_message(
                                window,
                                text(
                                    "Калибровка сброшена. После следующего рейда приложение заново определит расположение полей. Журнал и снимки сохранены.",
                                    "Calibration reset. The next raid will recalibrate the layout. Your journal and captures are unchanged.",
                                ),
                                MB_ICONINFORMATION,
                            );
                        } else {
                            show_message(
                                window,
                                text(
                                    "Не удалось сбросить калибровку.",
                                    "Could not reset calibration.",
                                ),
                                MB_ICONERROR,
                            );
                        }
                    }
                    (OCR, 0) => {
                        if !self.demo
                            && !self.ocr
                            && show_message(
                                window,
                                if crate::windows::save_raid_screens() {
                                    text(
                                        "Снимки итогов рейда с именами будут сохраняться на этом ПК. Включить распознавание?",
                                        "Raid results including names will be saved on this PC. Enable recognition?",
                                    )
                                } else if crate::outcomes::sheet::enabled() {
                                    text(
                                        "Диагностика сохраняет миниатюры активного окна Tarkov после рейда на этом ПК. Включить распознавание?",
                                        "Diagnostics saves local thumbnails of the active Tarkov window after raids. Enable recognition?",
                                    )
                                } else {
                                    text(
                                        "После рейда Windows прочитает часть активного окна Tarkov. Снимки обрабатываются в памяти. В журнале останется только исход. Включить распознавание?",
                                        "After each raid Windows reads part of the active Tarkov window in memory. Only the result is stored locally. Enable recognition?",
                                    )
                                },
                                MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION,
                            ) != IDYES
                        {
                            return Some(0);
                        }
                        if self.demo || crate::windows::save_ocr(!self.ocr) {
                            self.ocr = !self.ocr;
                            self.setting_labels();
                        } else {
                            show_message(
                                window,
                                text("Не удалось сохранить настройку.", "Could not save setting."),
                                MB_ICONERROR,
                            );
                        }
                    }
                    (UNINSTALL, 0) => {
                        if !self.demo
                            && let Some(uninstaller) = crate::windows::uninstaller()
                        {
                            let answer = show_message(
                                window,
                                text(
                                    "Удалить Tarkov Stats и его ярлыки? Далее можно будет выбрать, сохранить ли журнал и данные на этом ПК.",
                                    "Uninstall Tarkov Stats and its shortcuts? You can choose whether to keep local data in the next step.",
                                ),
                                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                            );
                            if answer == IDYES {
                                if crate::windows::start_uninstaller(uninstaller) {
                                    DestroyWindow(window);
                                } else {
                                    show_message(
                                        window,
                                        text(
                                            "Не удалось запустить удаление.",
                                            "Could not start the uninstaller.",
                                        ),
                                        MB_ICONERROR,
                                    );
                                }
                            }
                        } else {
                            show_message(
                                window,
                                text(
                                    "Удаление доступно для приложения, установленного через установщик.",
                                    "Uninstall is available for copies installed through Setup.",
                                ),
                                MB_ICONINFORMATION,
                            );
                        }
                    }
                    (id, 0) if (FIRST_DAY..FIRST_DAY + CALENDAR_DAYS as u16).contains(&id) => {
                        self.select_day(window, i32::from(id - FIRST_DAY));
                    }
                    _ => return None,
                },
                WM_NOTIFY => {
                    let notification = &*(lp as *const NMHDR);
                    if notification.idFrom == SEASON as usize && notification.code == DTN_DROPDOWN {
                        let calendar =
                            SendMessageW(self.season_picker, DTM_GETMONTHCAL, 0, 0) as HWND;
                        if !calendar.is_null() {
                            // The themed calendar ignores MCM_SETCOLOR.
                            SetWindowTheme(calendar, w!(""), w!(""));
                            for (part, color) in [
                                (MCSC_BACKGROUND, PANEL),
                                (MCSC_MONTHBK, PANEL),
                                (MCSC_TEXT, TEXT),
                                (MCSC_TITLEBK, 0x9e958a),
                                (MCSC_TITLETEXT, BACKGROUND),
                                (MCSC_TRAILINGTEXT, MUTED),
                            ] {
                                SendMessageW(
                                    calendar,
                                    MCM_SETCOLOR,
                                    part as usize,
                                    color as LPARAM,
                                );
                            }
                        }
                        return Some(0);
                    }
                    if notification.idFrom == SEASON as usize
                        && notification.code == DTN_DATETIMECHANGE
                    {
                        let d = (*(lp as *const NMDATETIMECHANGE)).st;
                        if let Some(date) =
                            NaiveDate::from_ymd_opt(d.wYear as i32, d.wMonth as u32, d.wDay as u32)
                            && date != self.season_start
                        {
                            if self.demo || crate::windows::save_season_start(date) {
                                self.season_start = date;
                            } else {
                                show_message(
                                    window,
                                    text(
                                        "Не удалось сохранить дату сезона.",
                                        "Could not save season date.",
                                    ),
                                    MB_ICONERROR,
                                );
                            }
                        }
                        return Some(0);
                    }
                    if notification.idFrom == HISTORY as usize {
                        if notification.code == LVN_GETDISPINFOW {
                            self.list_text(&mut (*(lp as *mut NMLVDISPINFOW)).item, false);
                            return Some(0);
                        }
                        if notification.code == NM_CUSTOMDRAW {
                            return Some(self.draw_history(&*(lp as *const NMLVCUSTOMDRAW)));
                        }
                        if matches!(notification.code, NM_CLICK | NM_RETURN) {
                            let index = if notification.code == NM_CLICK {
                                (*(lp as *const NMITEMACTIVATE)).iItem
                            } else {
                                SendMessageW(
                                    self.history,
                                    LVM_GETNEXTITEM,
                                    usize::MAX,
                                    LVNI_SELECTED as LPARAM,
                                ) as i32
                            };
                            if index >= 0 {
                                self.open_raid(window, index as usize);
                            }
                            return Some(0);
                        }
                    }
                    if notification.idFrom != MAPS_LIST as usize {
                        return None;
                    }
                    if notification.code == LVN_GETDISPINFOW {
                        self.list_text(&mut (*(lp as *mut NMLVDISPINFOW)).item, true);
                        return Some(0);
                    }
                    if notification.code == NM_CUSTOMDRAW {
                        return Some(self.draw_location(&*(lp as *const NMLVCUSTOMDRAW)));
                    }
                    if !matches!(notification.code, NM_CLICK | NM_RETURN) {
                        return None;
                    }
                    let index = SendMessageW(
                        self.maps,
                        LVM_GETNEXTITEM,
                        usize::MAX,
                        LVNI_SELECTED as LPARAM,
                    );
                    if let Some((slug, _)) = self.ranked_maps.get(index as usize) {
                        self.chosen = (self.chosen.as_ref() != Some(slug)).then(|| slug.clone());
                        self.filter(window);
                    }
                }
                WM_DRAWITEM => {
                    let item = &*(lp as *const DRAWITEMSTRUCT);
                    let Some(pass) = Canvas::begin(
                        item.hDC,
                        item.rcItem,
                        if item.CtlID >= FIRST_DAY as u32 {
                            Layer::Day
                        } else {
                            Layer::Button
                        },
                    ) else {
                        return Some(0);
                    };
                    let canvas = &pass;
                    let bounds = logical(item.rcItem);
                    let focused = item.itemState & ODS_FOCUS != 0;
                    let selected = item.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0
                        || item.CtlID == MODE as u32 + self.mode as u32;
                    if let Some(index) = item.CtlID.checked_sub(FIRST_DAY.into())
                        && index < CALENDAR_DAYS as u32
                    {
                        let day = self.day_at(index as usize);
                        self.draw_date(canvas, bounds, day, focused);
                        return Some(1);
                    }
                    let id = item.CtlID as u16;
                    if matches!(id, KILLS_TAB | STATS_TAB) {
                        let active = (id == STATS_TAB) == self.show_stats;
                        fill(
                            canvas,
                            &bounds,
                            if active {
                                0x201f16
                            } else if selected {
                                INPUT
                            } else {
                                PANEL
                            },
                        );
                        canvas.text(
                            if id == STATS_TAB {
                                text("Статистика и опыт", "Stats and XP")
                            } else {
                                text("Убийства", "Kills")
                            },
                            bounds,
                            self.font,
                            if active { GREEN } else { TEXT },
                            true,
                        );
                        if active {
                            fill(
                                canvas,
                                &RECT {
                                    top: bounds.bottom - 2,
                                    ..bounds
                                },
                                GREEN,
                            );
                        }
                        if focused {
                            frame(canvas, &bounds, MUTED);
                        }
                        return Some(1);
                    }
                    if id == UPDATE {
                        self.update_icon(canvas, bounds, focused, selected);
                        return Some(1);
                    }
                    if (QUICK..QUICK + 4).contains(&id) || id == APPLY_RANGE {
                        self.draw_quick(canvas, bounds, id, focused, selected);
                        return Some(1);
                    }
                    if (MODE..MODE + 5).contains(&id) || (ROLE..=172).contains(&id) {
                        self.draw_filter(
                            canvas,
                            bounds,
                            id,
                            focused,
                            item.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0,
                        );
                        return Some(1);
                    }
                    if self.draw_extra(
                        canvas,
                        bounds,
                        id,
                        focused,
                        selected,
                        item.itemState & ODS_DISABLED != 0,
                    ) {
                        return Some(1);
                    }
                    if matches!(id, LANGUAGE | ENGLISH) {
                        let active = (id == ENGLISH) == (text("ru", "en") == "en");
                        fill(canvas, &bounds, PANEL);
                        rounded(
                            canvas,
                            bounds,
                            if active { BORDER } else { INPUT },
                            if focused {
                                TEXT
                            } else if active {
                                MUTED
                            } else {
                                BORDER
                            },
                            10,
                        );
                        canvas.text(
                            if id == ENGLISH { "EN" } else { "RU" },
                            bounds,
                            self.font,
                            if active { TEXT } else { MUTED },
                            true,
                        );
                        return Some(1);
                    }
                    let header_link = matches!(item.CtlID as u16, SITE | HOME | PROFILE);
                    fill(
                        canvas,
                        &bounds,
                        if selected {
                            BORDER
                        } else if header_link {
                            PANEL
                        } else {
                            INPUT
                        },
                    );
                    if item.CtlType == ODT_BUTTON && (!header_link || focused) {
                        rounded(
                            canvas,
                            bounds,
                            if selected { BORDER } else { INPUT },
                            if focused { TEXT } else { BORDER },
                            9,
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
                    let color = if id == UNINSTALL {
                        0xaeb4f3
                    } else if item.itemState & ODS_DISABLED == 0 {
                        TEXT
                    } else {
                        MUTED
                    };
                    let font = match id {
                        SITE => self.heading,
                        HOME | PROFILE | TEST_SOUND | SUPPORT | RESET_LAYOUT | SHARE_POLICY => {
                            self.small
                        }
                        _ => self.font,
                    };
                    if matches!(
                        id,
                        TEST_SOUND | SUPPORT | RESET_LAYOUT | QUIT | UNINSTALL | SHARE_POLICY
                    ) {
                        canvas.text(&value, bounds, font, color, true);
                    } else {
                        draw_text(
                            canvas,
                            &value,
                            bounds.left + 8,
                            bounds.top + (bounds.bottom - bounds.top - 18).max(0) / 2,
                            font,
                            color,
                            bounds.right - bounds.left - if id == SITE { 9 } else { 14 },
                        );
                    }
                    return Some(1);
                }
                _ => return None,
            }
        }
        Some(0)
    }

    fn draw_location(&self, item: &NMLVCUSTOMDRAW) -> LRESULT {
        let d = &item.nmcd;
        if d.dwDrawStage == CDDS_PREPAINT {
            return CDRF_NOTIFYITEMDRAW as LRESULT;
        }
        if d.dwDrawStage != CDDS_ITEMPREPAINT {
            return CDRF_DODEFAULT as LRESULT;
        }
        let mut row = d.rc;
        row.right = list_width_px(self.maps);
        let Some(canvas) = Canvas::begin(d.hdc, row, Layer::Locations) else {
            return CDRF_DODEFAULT as LRESULT;
        };
        self.location_row(
            &canvas,
            row,
            d.dwItemSpec,
            scroll::hover_index(self.maps) == Some(d.dwItemSpec),
        );
        CDRF_SKIPDEFAULT as LRESULT
    }

    fn location_row(&self, dc: &Canvas, row: RECT, index: usize, hovered: bool) {
        let Some((slug, n)) = self.ranked_maps.get(index) else {
            return;
        };
        let active = self.chosen.as_ref() == Some(slug);
        unsafe {
            let row = logical(row);
            let tint = self.map_stats.get(slug).map_or(MUTED, |s| s.color());
            fill(
                dc,
                &row,
                if hovered || active {
                    scroll::tint(tint)
                } else {
                    PANEL
                },
            );
            if hovered || active {
                fill(dc, &RECT { right: 3, ..row }, tint);
            }
            let y = (row.top + row.bottom) / 2;
            let wide = row.right > 170;
            let with_tile = self.mode != ARENA
                && (wide || self.design == 2)
                && TILE_MAPS.contains(&slug.as_str());
            let x = if with_tile {
                if wide { 42 } else { 33 }
            } else {
                7
            };
            if self.design == 2 && wide {
                let track = RECT {
                    left: x,
                    top: row.bottom - 3,
                    right: row.right - 10,
                    bottom: row.bottom - 1,
                };
                fill(dc, &track, INPUT);

                if *n > 0 {
                    let peak = self
                        .ranked_maps
                        .iter()
                        .map(|m| m.1)
                        .max()
                        .unwrap_or(1)
                        .max(1);
                    fill(
                        dc,
                        &RECT {
                            right: x + ((track.right - x) * (*n as i32) / peak as i32).max(2),
                            ..track
                        },
                        MUTED,
                    );
                }
            }
            if with_tile && let Some(i) = TILE_MAPS.iter().position(|m| *m == slug) {
                let w = if wide { 34 } else { 29 };
                dc.map(i, if wide { 3 } else { 1 }, y - w * 3 / 8, w);
            }
            draw_text(
                dc,
                label(slug),
                x,
                y - 10,
                if row.right < 205 {
                    self.small
                } else {
                    self.font
                },
                TEXT,
                row.right - x - if wide { 39 } else { 30 },
            );
            let value = n.to_string();
            draw_text(
                dc,
                &value,
                row.right - if wide { 10 } else { 3 } - value.len() as i32 * 8,
                y - 10,
                self.font,
                if active { TEXT } else { MUTED },
                34,
            );
            // The chosen map keeps its statistics color. Keyboard focus remains
            // independently visible as a matching right edge, never a white outline.
            if GetFocus() == self.maps
                && SendMessageW(self.maps, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0
                && SendMessageW(self.maps, LVM_GETITEMSTATE, index, LVIS_FOCUSED as LPARAM) != 0
            {
                fill(
                    dc,
                    &RECT {
                        left: row.right - 3,
                        ..row
                    },
                    tint,
                );
            }
        }
    }

    fn paint(&self, window: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let target = BeginPaint(window, &mut paint);
            let (width, height) = size(window);
            let mut bounds = RECT::default();
            GetClientRect(window, &mut bounds);
            let Some(pass) = Canvas::begin(target, bounds, Layer::Page) else {
                EndPaint(window, &paint);
                return;
            };
            let dc = &pass;
            fill(dc, &logical(bounds), BACKGROUND);
            let draw = |value: &str, x, y, font, color, max_width| {
                draw_text(dc, value, x, y, font, color, max_width)
            };
            let rule = |left, top, right, bottom| {
                fill(
                    dc,
                    &RECT {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    BORDER,
                );
            };
            fill(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: 51,
                },
                PANEL,
            );
            rule(0, 50, width, 51);
            if !self.settings_open && !self.status.is_empty() && width > 700 {
                draw(&self.status, 265, 16, self.small, MUTED, width - 473);
            }

            if self.settings_open {
                self.paint_settings(dc, SettingsLayout::new(width, height));
            } else if let Some(i) = self.position() {
                if self.raids[self.entries[i]].arena.is_some() {
                    self.paint_arena(dc, width, i);
                } else {
                    self.paint_details(dc, width, height, i);
                }
            } else {
                self.dashboard(dc, width, height);
            }
            drop(pass);
            EndPaint(window, &paint);
        }
    }
}

fn size(window: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    unsafe { GetClientRect(window, &mut rect) };
    (dip(rect.right), dip(rect.bottom))
}

pub(crate) fn show_border_message(window: HWND, message: &str, flags: MESSAGEBOX_STYLE) -> i32 {
    unsafe {
        MessageBoxExW(
            window,
            wide(message).as_ptr(),
            w!("Tarkov Stats"),
            flags,
            crate::windows::dialog_language(),
        )
    }
}

fn show_message(window: HWND, message: &str, flags: MESSAGEBOX_STYLE) -> i32 {
    unsafe { MessageBoxW(window, wide(message).as_ptr(), w!("Tarkov Stats"), flags) }
}

fn draw_text(dc: &Canvas, value: &str, x: i32, y: i32, font: HFONT, c: u32, width: i32) {
    dc.text(
        value,
        RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + 44,
        },
        font,
        c,
        false,
    )
}

fn motion_allowed() -> bool {
    let mut enabled = 0i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        ) != 0
            && enabled != 0
    }
}

// Draw one small antialiased circle in memory, then transfer the cell in one GDI call.
// Input contains only known durations from the selected rows. Round half-seconds up.
fn median_duration(values: &mut [i64]) -> Option<i64> {
    let len = values.len();
    if len == 0 {
        return None;
    }
    let (left, &mut upper, _) = values.select_nth_unstable(len / 2);
    if len % 2 == 1 {
        Some(upper)
    } else {
        let lower = *left.iter().max()?;
        Some(upper - (upper - lower) / 2)
    }
}
#[test]
fn median_ignores_outliers_and_rounds_to_seconds() {
    assert_eq!(median_duration(&mut []), None);
    assert_eq!(median_duration(&mut [0]), Some(0));
    assert_eq!(median_duration(&mut [8000, 200, 210]), Some(210));
    assert_eq!(median_duration(&mut [200, 8000, 210, 215]), Some(213));
}
fn precise(seconds: i64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

impl Journal {
    fn fade_window(&mut self, window: HWND, hiding: bool) -> bool {
        if !motion_allowed() {
            return false;
        }
        unsafe {
            let flags = GetWindowLongW(window, GWL_EXSTYLE);
            SetWindowLongW(window, GWL_EXSTYLE, flags | WS_EX_LAYERED as i32);
            if SetLayeredWindowAttributes(window, 0, if hiding { 255 } else { 0 }, LWA_ALPHA) == 0
                || SetTimer(window, FADE, 16, None) == 0
            {
                SetWindowLongW(window, GWL_EXSTYLE, flags);
                return false;
            }
        }
        self.fade = Some((std::time::Instant::now(), hiding));
        true
    }

    fn position(&self) -> Option<usize> {
        let id = self.detail.as_ref()?;
        self.entries
            .iter()
            .position(|idx| self.raids[*idx].id == *id)
    }

    fn open_raid(&mut self, window: HWND, i: usize) {
        let Some(&index) = self.entries.get(i) else {
            return;
        };
        self.show_stats = false;
        self.detail_offset = 0;
        self.stop_kills(window);
        self.xp_animation = None;
        unsafe {
            KillTimer(window, 4);
        }
        if motion_allowed()
            && self.raids[index]
                .combat
                .as_ref()
                .is_some_and(|s| s.progress.is_some())
        {
            self.xp_animation = Some(std::time::Instant::now());
            unsafe {
                SetTimer(window, 4, 16, None);
            }
        }
        self.detail = Some(self.raids[index].id.clone());

        self.layout(window);
        unsafe {
            let focus = GetFocus();
            for (button, ok) in [
                (self.nav[1], i > 0),
                (self.nav[2], i + 1 < self.entries.len()),
            ] {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    button,
                    i32::from(ok),
                );
            }
            if !self.nav.contains(&focus)
                || windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(focus) == 0
            {
                focus_control(self.nav[0]);
            }
            InvalidateRect(window, ptr::null(), 0);
        }
    }

    fn back(&mut self, window: HWND) {
        let pos = self.position();
        self.detail = None;
        self.layout(window);
        self.restore_history(window, pos);
    }

    fn restore_history(&self, window: HWND, pos: Option<usize>) {
        unsafe {
            if let Some(i) = pos.filter(|i| *i < self.entries.len()) {
                let state = LVITEMW {
                    stateMask: LVIS_FOCUSED | LVIS_SELECTED,
                    state: LVIS_FOCUSED,
                    ..Default::default()
                };
                SendMessageW(
                    self.history,
                    LVM_SETITEMSTATE,
                    i,
                    &state as *const _ as LPARAM,
                );
                SendMessageW(self.history, LVM_ENSUREVISIBLE, i, 0);
            }
            focus_control(self.history);
            RETURN_LISTS.set(Some([self.maps, self.history]));
            // The owner-data list was hidden when filter() updated its item count.
            // Invalidate it and its scrollbar after restoring visibility and focus.
            RedrawWindow(
                window,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
    }

    fn draw_history(&self, item: &NMLVCUSTOMDRAW) -> LRESULT {
        let d = &item.nmcd;
        if d.dwDrawStage == CDDS_PREPAINT {
            return CDRF_NOTIFYITEMDRAW as LRESULT;
        }
        if d.dwDrawStage != CDDS_ITEMPREPAINT {
            return CDRF_DODEFAULT as LRESULT;
        }
        let Some(index) = self.entries.get(d.dwItemSpec) else {
            return CDRF_DODEFAULT as LRESULT;
        };
        let r = &self.raids[*index];
        let Ok(start) = DateTime::parse_from_rfc3339(&r.started_at) else {
            return CDRF_DODEFAULT as LRESULT;
        };
        let start = start.with_timezone(&Local);
        let dc = d.hdc;
        let mut row = RECT {
            left: LVIR_BOUNDS as i32,
            ..Default::default()
        };
        if unsafe {
            SendMessageW(
                self.history,
                LVM_GETITEMRECT,
                d.dwItemSpec,
                &mut row as *mut RECT as LPARAM,
            )
        } == 0
        {
            return CDRF_DODEFAULT as LRESULT;
        }
        let space = dip(list_width_px(self.history));
        row.right = px(space);
        let Some(canvas) = Canvas::begin(dc, row, Layer::History) else {
            return CDRF_DODEFAULT as LRESULT;
        };
        let dc = &canvas;
        self.history_row(
            dc,
            logical(row),
            space,
            r,
            start,
            d.dwItemSpec,
            scroll::hover_index(self.history) == Some(d.dwItemSpec),
        );
        CDRF_SKIPDEFAULT as LRESULT
    }
    fn paint_arena(&self, dc: &Canvas, width: i32, pos: usize) {
        let r = &self.raids[self.entries[pos]];
        let edge = ((width - 880) / 2).max(16);
        let area = width - 2 * edge;

        let draw = |v: &str, x, y, f, c, w| draw_text(dc, v, x, y, f, c, w);
        let Ok(start) = DateTime::parse_from_rfc3339(&r.started_at) else {
            return;
        };
        let start = start.with_timezone(&Local);
        let end = r
            .ended_at
            .as_ref()
            .or(r.estimated_end.as_ref())
            .and_then(|v| DateTime::parse_from_rfc3339(v).ok())
            .map(|e| e.with_timezone(&Local));
        let unknown = "—".to_string();
        let actual = r.combat.as_ref().and_then(|s| s.seconds);
        let time = actual
            .map(|v| precise(i64::from(v)))
            .or_else(|| end.map(|t| precise((t - start).num_seconds())))
            .unwrap_or(unknown.clone());
        let fmt = if end.is_some_and(|t| t.date_naive() != start.date_naive()) {
            "%d.%m  %H:%M:%S"
        } else {
            "%H:%M:%S"
        };
        draw(
            &format!(
                "{}    ·    {} {} / {}",
                start.format("%d.%m.%Y"),
                if r.arena.is_some() {
                    text("Матч", "Match")
                } else {
                    text("Рейд", "Raid")
                },
                pos + 1,
                self.entries.len()
            ),
            edge,
            129,
            self.small,
            MUTED,
            area,
        );
        let mut map_x = edge;
        if let Some(i) = TILE_MAPS.iter().position(|m| *m == r.map) {
            dc.map(i, edge, 157, 40);
            map_x += 51;
        }
        draw(
            label(&r.map),
            map_x,
            151,
            if area < 500 && label(&r.map).chars().count() > 10 {
                self.bold
            } else {
                self.title
            },
            TEXT,
            area - 118 - (map_x - edge),
        );
        draw(&time, width - edge - 114, 160, self.bold, TEXT, 114);
        let mut tiles = vec![
            (text("Начало", "Started"), start.format(fmt).to_string()),
            (
                text("Завершение", "Ended"),
                end.map(|e| e.format(fmt).to_string())
                    .unwrap_or(unknown.clone()),
            ),
        ];
        if let Some(m) = &r.arena {
            tiles.extend([
                (text("Смерти", "Deaths"), m.deaths.to_string()),
                (
                    text("Раундов завершено", "Rounds finished"),
                    if m.finished > 0 {
                        m.finished.to_string()
                    } else {
                        unknown.clone()
                    },
                ),
                (text("Игра", "Game"), "Arena".into()),
                (
                    text("Размер группы", "Party size"),
                    m.party.map(|n| n.to_string()).unwrap_or(unknown.clone()),
                ),
                (
                    text("Признак режима", "Mode signal"),
                    m.system.unwrap_or("—").into(),
                ),
                (
                    text("Конец матча", "Match end"),
                    if end.is_some() {
                        text("Записан", "Recorded").into()
                    } else {
                        text("Нет записи", "Not recorded").into()
                    },
                ),
            ]);
        }
        let cols = if area >= 675 { 4 } else { 2 };
        let step = if cols == 4 { 70 } else { 56 };
        let network_y = 221 + 8 / cols * step;
        for (i, (k, v)) in tiles.drain(..).enumerate() {
            let x = edge + i as i32 % cols * (area / cols);
            let y = 216 + i as i32 / cols * step;
            draw(k, x, y, self.small, MUTED, area / cols - 5);
            let color = TEXT;
            draw(&v, x, y + 18, self.heading, color, area / cols - 5);
        }
        {
            for y in [202, network_y] {
                fill(
                    dc,
                    &RECT {
                        left: edge,
                        right: width - edge,
                        top: y,
                        bottom: y + 1,
                    },
                    BORDER,
                );
            }
        }
        if r.arena.is_some() {
            draw(
                text(
                    "Счёт и победитель не записаны",
                    "Score and winner not recorded",
                ),
                edge,
                network_y + 14,
                self.heading,
                TEXT,
                area,
            );
            draw(
                text(
                    "События Dead и Finished из журнала игры.",
                    "Counts use Dead and Finished events.",
                ),
                edge,
                network_y + 48,
                self.small,
                MUTED,
                area,
            );
        }
    }
}

#[cfg(test)]
mod dashboard_tests {
    use super::*;
    #[test]
    fn journal_revision_tracks_new_rows_and_updates() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE raids (id TEXT, map TEXT)")
            .unwrap();
        let initial = journal_revision(&db).unwrap();
        assert_eq!(initial, journal_revision(&db).unwrap());
        db.execute_batch("INSERT INTO raids VALUES ('1','woods')")
            .unwrap();
        let added = journal_revision(&db).unwrap();
        assert_ne!(initial, added);
        db.execute_batch("UPDATE raids SET map='customs'").unwrap();
        assert_ne!(added, journal_revision(&db).unwrap());
    }

    #[test]
    fn catalogue_hides_unplayed_after_five_distinct_eft_maps() {
        for n in [0, 1, 4, 5, 6] {
            let stats = MAPS
                .iter()
                .take(n)
                .map(|(slug, _, _)| {
                    (
                        slug.to_string(),
                        Stats {
                            raids: 1,
                            ..Default::default()
                        },
                    )
                })
                .collect();

            for mode in 0..ARENA {
                let maps = rank_maps(&stats, mode, false);
                assert_eq!(maps.len(), if n < 5 { MAPS.len() } else { n });
                assert_eq!(maps.iter().any(|m| m.0 == "end-of-the-line"), n < 5);
                assert_eq!(rank_maps(&BTreeMap::new(), mode, false).len(), MAPS.len());
                assert_eq!(maps.iter().filter(|m| m.1 == 1).count(), n);
                assert!(maps[n..].iter().all(|m| m.1 == 0));
            }
            assert_eq!(rank_maps(&stats, ARENA, false).len(), n);
        }
    }

    #[test]
    fn one_map_day_after_five_maps_shows_only_that_map() {
        let stats = BTreeMap::from([(
            "customs".to_owned(),
            Stats {
                raids: 2,
                ..Default::default()
            },
        )]);
        assert_eq!(rank_maps(&stats, 2, true), vec![("customs".to_owned(), 2)]);
        assert!(rank_maps(&BTreeMap::new(), 0, true).is_empty());
        assert_eq!(rank_maps(&stats, 2, false).len(), MAPS.len());
    }
    #[test]
    fn scav_uses_pmc_order_and_independent_visibility() {
        let pmc = BTreeMap::from([("woods".to_string(), 6), ("factory".to_string(), 12)]);
        for n in 0..=5 {
            let current = MAPS
                .iter()
                .take(n)
                .map(|(slug, _, _)| {
                    (
                        slug.to_string(),
                        Stats {
                            raids: 1,
                            ..Default::default()
                        },
                    )
                })
                .collect();
            let mut list = rank_maps(&current, 2, false);
            scav_order(&mut list, &pmc);
            assert_eq!(list.len(), if n < 5 { MAPS.len() } else { 5 });
            assert_eq!(list.iter().map(|m| m.1).sum::<u32>(), n as u32);
            if n == 0 {
                assert_eq!(list[0].0, "factory");
                assert_eq!(list[1].0, "woods");
            }
        }
    }
    #[test]
    fn map_scroll_tracks_identity_and_clamps_missing_rows() {
        let previous = [
            ("woods".into(), 10),
            ("labs".into(), 8),
            ("factory".into(), 1),
        ];
        let next = [("labs".into(), 5), ("woods".into(), 3)];
        assert_eq!(map_anchor(&previous, 0, &next), 1);
        assert_eq!(map_anchor(&previous, 1, &next), 0);
        assert_eq!(map_anchor(&previous, 2, &next), 1);
        assert_eq!(map_anchor(&previous, 2, &[]), 0);
    }

    #[test]
    fn map_order_uses_filtered_totals() {
        let stats = [
            ("customs", 17),
            ("factory", 6),
            ("woods", 10),
            ("shoreline", 3),
            ("ground-zero", 4),
            ("interchange", 4),
            ("labs", 0),
            ("streets", 0),
        ]
        .into_iter()
        .map(|(m, raids)| {
            (
                m.to_string(),
                Stats {
                    raids,
                    ..Default::default()
                },
            )
        })
        .collect();
        let pvp = rank_maps(&stats, 2, false);
        assert_eq!(pvp[0].0, "customs");
        assert_eq!(pvp.len(), 6);
        assert!(!pvp.iter().any(|(slug, n)| slug == "labs" || *n == 0));
        let pve = rank_maps(&BTreeMap::new(), 3, false);
        assert_eq!(pve.len(), MAPS.len());
        assert!(pve.iter().all(|m| m.1 == 0));
    }
    #[test]
    fn period_totals_use_the_same_kill_evidence_as_raid_cards() {
        let mut row = RaidRow {
            combat: None,
            id: "fixture".into(),
            map: "woods".into(),
            started_at: String::new(),
            ended_at: None,
            estimated_end: None,
            role: Some("pmc".into()),
            screen_seconds: None,
            outcome: Some("killed".into()),
            mode: None,
            in_party: None,
            preparation: None,
            network: None,
            arena: None,
            reconnects: 0,
            fast_reconnects: 0,
        };
        use crate::combat::{KillCount, Stats as Combat};
        let summarize = |row: &RaidRow| {
            let mut s = Stats::default();
            s.add(row, None);
            s
        };
        let empty = summarize(&row);
        assert_eq!(empty.kills_label(), KillCount::Unknown.label());
        assert_eq!(empty.kd_raids, 0);
        let mut false_zero = Combat {
            kills: Some(0),
            ..Default::default()
        };
        false_zero.xp_parts.insert("eliminations".into(), 100);
        row.combat = Some(false_zero);
        let conflict = summarize(&row);
        assert_eq!(conflict.kills_label(), KillCount::Unknown.label());
        assert_eq!(conflict.kd_raids, 0);
        for role in ["pmc", "scav"] {
            row.role = Some(role.into());
            row.combat = Some(Combat {
                kills: Some(0),
                ..Default::default()
            });
            let zero = summarize(&row);
            assert_eq!(zero.kills_label(), "0");
            assert_eq!(zero.kd(), "0.00");
            assert_eq!(zero.faction_kd(zero.kd_pmc), "0.00");
            assert_eq!(zero.faction_kd(zero.kd_other), "0.00");
        }
        row.combat = Some(Combat {
            kills: Some(4),
            victims: vec!["SCAV".into()],
            ..Default::default()
        });
        let mut mixed = summarize(&row);
        assert_eq!(mixed.kills_label(), "4");
        assert_eq!(mixed.kd(), "4.00");
        assert_eq!(mixed.faction_kd(mixed.kd_pmc), "-");
        assert_eq!(mixed.faction_kd(mixed.kd_other), "\u{2265} 1.00");
        assert_eq!(mixed.kd_classified_raids, 0);
        row.combat = Some(Combat {
            victims: vec!["USEC".into(), "SCAV".into()],
            ..Default::default()
        });
        let partial = summarize(&row);
        assert_eq!(partial.kills_label(), KillCount::AtLeast(2).label());
        assert_eq!(partial.kd_raids, 0);
        mixed.add(&row, None);
        row.combat = None;
        mixed.add(&row, None);
        assert_eq!(mixed.kills_label(), KillCount::AtLeast(6).label());
        assert_eq!((mixed.kd_raids, mixed.raids, mixed.kd_deaths), (1, 3, 1));
        assert_eq!(mixed.kd(), "4.00");
        assert_eq!(mixed.faction_kd(mixed.kd_pmc), "-");
    }

    #[test]
    fn survival_counts_run_throughs_but_ignores_unknowns() {
        let mut row = RaidRow {
            combat: None,
            id: "1".into(),
            map: "woods".into(),
            started_at: String::new(),
            ended_at: None,
            estimated_end: None,
            role: None,
            screen_seconds: None,
            outcome: None,
            mode: None,
            in_party: None,
            preparation: None,
            network: None,
            arena: None,
            reconnects: 0,
            fast_reconnects: 0,
        };
        let mut s = Stats::default();
        s.add(&row, None);
        assert_eq!(s.rate(), "—");
        let mut sample = Stats::default();
        row.combat = Some(crate::combat::Stats {
            kills: Some(5),
            victims: ["USEC", "PMC", "SCAV", "GUARD", "UNKNOWN"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        });
        sample.add(&row, None);
        row.outcome = Some("survived".into());
        sample.add(&row, None);
        assert_eq!(sample.kd(), "—");
        row.outcome = Some("killed".into());
        sample.add(&row, None);
        row.combat = None;
        sample.add(&row, None);
        assert_eq!(
            (sample.kd_pmc, sample.kd_other, sample.kd_deaths),
            (4, 4, 1)
        );
        assert_eq!(
            (sample.kd(), sample.kd_raids, sample.raids),
            ("10.00".into(), 2, 4)
        );
        row.outcome = Some("killed".into());
        s.add(&row, Some(580));
        assert_eq!(s.color(), RED);
        row.outcome = Some("survived".into());
        s.add(&row, None);
        assert_eq!((s.color(), s.rate()), (ORANGE, "50%".to_string()));
        assert_eq!(precise(s.seconds / s.timed as i64), "09:40");
        let mut only_win = Stats::default();
        only_win.add(&row, None);
        assert_eq!(only_win.color(), GREEN);
        row.outcome = Some("missing".into());
        s.add(&row, None);
        assert_eq!(s.rate(), "33%");
        let mut profile = Stats::default();
        for (outcome, n) in [("survived", 7), ("killed", 2), ("runner", 1)] {
            row.outcome = Some(outcome.into());
            for _ in 0..n {
                profile.add(&row, None);
            }
        }
        assert_eq!(profile.rate(), "70%");
        profile.add(&row, None);
        profile.add(&row, None);
        assert_eq!(profile.rate(), "58%");
        for outcome in ["missing", "left"] {
            row.outcome = Some(outcome.into());
            profile.add(&row, None);
        }
        assert_eq!(profile.rate(), "50%");
        assert_eq!(profile.raids, 14);
        for (outcome, color) in [("runner", 0xffffff), ("missing", MISSING), ("left", YELLOW)] {
            row.outcome = Some(outcome.into());
            let mut day = Stats::default();
            day.add(&row, None);
            assert_eq!(day.color(), color);
        }
        row.screen_seconds = Some(85);
        row.combat = Some(crate::combat::Stats {
            seconds: Some(128),
            ..Default::default()
        });
        assert_eq!(duration_label(&row), "01:25");
    }
}
