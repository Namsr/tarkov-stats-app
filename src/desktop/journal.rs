use super::*;
pub(super) const KILL_TIMER: usize = 6;
pub(super) const FILTER_TIMER: usize = 5;
#[derive(Default)]
pub(super) struct FilterMotion {
    previous: Option<([usize; 2], Option<NaiveDate>)>,
    started: Option<std::time::Instant>,
    from: [Option<(i32, i32)>; 2],
    progress: f32,
    old_day: Option<NaiveDate>,
    day_changed: bool,
}
fn segment(controls: &[HWND], index: usize) -> (i32, i32) {
    let mut origin = RECT::default();
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(controls[0], &mut origin);
        GetWindowRect(controls[index], &mut r);
    }
    (dip(r.left - origin.left), dip(r.right - origin.left))
}
fn slide(from: Option<(i32, i32)>, to: (i32, i32), progress: f32) -> (i32, i32) {
    let Some((l, r)) = from else { return to };
    let mix = |a: i32, b: i32| a + ((b - a) as f32 * progress).round() as i32;
    (mix(l, to.0), mix(r, to.1))
}

const XP_DURATION_MS: u128 = 525;

// The account button is owner drawn; its actual HWND caption is the handoff
// code/status set by refresh(), not a permanently hard-coded sign-in label.
fn account_button_presentation(caption: &str) -> (String, bool) {
    let sign_in = text("Войти", "Sign in");
    let account = text("Аккаунт", "Account");
    let caption = if caption.is_empty() { sign_in } else { caption };
    let icon = caption == sign_in || caption == account;
    (
        if icon {
            format!("      {caption}")
        } else {
            caption.to_owned()
        },
        icon,
    )
}
pub(super) const DAY_TIP: u32 = WM_APP + 47;
pub(super) unsafe extern "system" fn day_events(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    index: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    };
    const LEAVE: u32 = 0x02a3;
    unsafe {
        if handle_day_pointer(hwnd, msg, lp, index) {
            return 0;
        }
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        match msg {
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                PostMessageW(GetParent(hwnd), DAY_TIP, index, 1);
            }
            WM_SETFOCUS
                if SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0 =>
            {
                PostMessageW(GetParent(hwnd), DAY_TIP, index, 1);
            }
            LEAVE | WM_KILLFOCUS => {
                PostMessageW(GetParent(hwnd), DAY_TIP, index, 0);
            }
            _ => {}
        }
        result
    }
}
pub(super) const ROLE: u16 = 170;
const EARLIER: u16 = 173;
const LATER: u16 = 174;
const ABOUT: u16 = 175;
const MAP_PICK: u16 = 176;
const TIP: u16 = 177;
pub(super) const KPREV: u16 = 178;
pub(super) const KNEXT: u16 = 179;
pub(super) const MISSING: u32 = 0x36188c;
pub(super) const YELLOW: u32 = 0x32dcff;
const MINT: u32 = 0x9de56b;
const INK: [u32; 5] = [MINT, RED, 0xe5e5e5, 0x5943cd, 0x339fff];
const SYMBOLS: [&str; 5] = ["👍", "☠", "🏃", "❓", "👎"];
fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
pub(super) fn outcome_index(r: &RaidRow) -> Option<usize> {
    ["survived", "killed", "runner", "missing", "left"]
        .iter()
        .position(|v| Some(*v) == r.outcome.as_deref())
}
pub(super) fn actual(r: &RaidRow) -> Option<i64> {
    r.screen_seconds
        .or_else(|| r.combat.as_ref()?.seconds)
        .map(i64::from)
}
pub(super) fn duration(r: &RaidRow) -> Option<i64> {
    actual(r).or_else(|| {
        let start = DateTime::parse_from_rfc3339(&r.started_at).ok()?;
        let end =
            DateTime::parse_from_rfc3339(r.ended_at.as_ref().or(r.estimated_end.as_ref())?).ok()?;
        let n = (end - start).num_seconds();
        (n >= 0).then_some(n)
    })
}
pub(super) fn duration_label(r: &RaidRow) -> String {
    duration(r)
        .map(|t| {
            format!(
                "{}{}",
                if actual(r).is_some() { "" } else { "≈ " },
                precise(t)
            )
        })
        .unwrap_or_else(|| "—".into())
}
pub(super) fn role_label(r: &RaidRow) -> &'static str {
    match r.role.as_deref() {
        Some("pmc") => text("ЧВК", "PMC"),
        Some("scav") => text("Дикий", "Scav"),
        _ => "—",
    }
}
pub(super) fn kill_count(r: &RaidRow) -> String {
    r.combat
        .as_ref()
        .map_or(crate::combat::KillCount::Unknown, |c| c.kill_total())
        .label()
}
fn pmc_kills(r: &RaidRow) -> String {
    r.combat
        .as_ref()
        .map_or(crate::combat::KillCount::Unknown, |c| c.pmc_kills())
        .label()
}
fn empty_kill_list(r: &RaidRow) -> String {
    use crate::combat::KillCount;
    match r
        .combat
        .as_ref()
        .map_or(KillCount::Unknown, |c| c.kill_total())
    {
        KillCount::Exact(0) => text("0 убийств", "0 kills").into(),
        KillCount::Exact(n) => format!(
            "{} {n} · {}",
            text("Убийств:", "Kills:"),
            text("подробности недоступны", "details unavailable")
        ),
        KillCount::AtLeast(n) => format!(
            "{} ≥ {n} · {}",
            text("Убийств:", "Kills:"),
            text("подробности недоступны", "details unavailable")
        ),
        KillCount::Unknown => {
            text("Количество убийств неизвестно", "Kill count unavailable").into()
        }
    }
}
fn num(v: Option<u32>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "—".into())
}
pub(super) fn extra_label(i: usize) -> &'static str {
    [
        text("ОБЩЕЕ", "ALL"),
        text("ЧВК", "PMC"),
        text("ДИКИЙ", "SCAV"),
        text("Предыдущий месяц", "Previous month"),
        text("Следующий месяц", "Next month"),
        text("О приложении", "About"),
        text("Все карты", "All maps"),
        text("Исходы", "Outcomes"),
        text("Предыдущая страница", "Previous page"),
        text("Следующая страница", "Next page"),
    ][i]
}
fn month(d: NaiveDate) -> &'static str {
    [
        text("Январь", "January"),
        text("Февраль", "February"),
        text("Март", "March"),
        text("Апрель", "April"),
        text("Май", "May"),
        text("Июнь", "June"),
        text("Июль", "July"),
        text("Август", "August"),
        text("Сентябрь", "September"),
        text("Октябрь", "October"),
        text("Ноябрь", "November"),
        text("Декабрь", "December"),
    ][d.month0() as usize]
}
fn cal_w(w: i32) -> i32 {
    ((w - Journal::content_left(w) - 16) * 46 / 100).min(410)
}
// Native popup messages arrive while extra_command holds the journal borrow.
pub(super) fn map_menu_draw(msg: u32, lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    unsafe {
        if msg == WM_MEASUREITEM {
            let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return false;
            }
            item.itemWidth = px(210) as u32;
            item.itemHeight = px(30) as u32;
            return true;
        }
        let item = &*(lp as *const DRAWITEMSTRUCT);
        if item.CtlType != ODT_MENU {
            return false;
        }
        let mut buf = [0u16; 128];
        let n = GetMenuStringW(
            item.hwndItem as HMENU,
            item.itemID,
            buf.as_mut_ptr(),
            buf.len() as i32,
            MF_BYCOMMAND,
        );
        let selected = item.itemState & ODS_SELECTED != 0;
        let mut r = item.rcItem;
        let saved = SaveDC(item.hDC);
        SetDCBrushColor(item.hDC, if selected { BORDER } else { PANEL });
        FillRect(item.hDC, &r, GetStockObject(DC_BRUSH));
        SelectObject(item.hDC, item.itemData as HFONT);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, TEXT);
        r.left += px(14);
        DrawTextW(
            item.hDC,
            buf.as_ptr(),
            n,
            &mut r,
            DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        RestoreDC(item.hDC, saved);
        true
    }
}
fn col_x(space: i32) -> [i32; 6] {
    [
        10,
        space * 17 / 100,
        space * 39 / 100,
        space * 52 / 100,
        space * 76 / 100,
        space * 91 / 100,
    ]
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HistoryHint {
    None,
    FirstRaid,
    Filtered,
}

fn history_hint(visible: usize, total: usize, ready: bool, filtered: bool) -> HistoryHint {
    match (visible, total, ready, filtered) {
        (0, 0, true, false) => HistoryHint::FirstRaid,
        (0, 0, false, _) => HistoryHint::None,
        (0, _, _, _) => HistoryHint::Filtered,
        _ => HistoryHint::None,
    }
}

fn per_page(w: i32, h: i32) -> usize {
    ((h - 389) / if w < 800 { 56 } else { 40 }).max(1) as usize
}
fn kill_rows(w: i32, h: i32, len: usize) -> usize {
    let n = per_page(w, h);
    if n >= len { n } else { per_page(w, h - 12) }
}
fn grouped(n: u32) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{} {:03}", grouped(n / 1000), n % 1000)
    }
}
fn faction_label(f: &str) -> &str {
    match f {
        "SCAV" => text("Дикий", "Scav"),
        "PMC" => text("ЧВК", "PMC"),
        "GUARD" => text("Свита", "Guard"),
        "BOSS" => text("Босс", "Boss"),
        "RAIDER" => text("Рейдер", "Raider"),
        "ROGUE" => text("Отступник", "Rogue"),
        "CULTIST" => text("Сектант", "Cultist"),
        "SNIPER" => text("Снайпер", "Sniper"),
        "GOON" => text("Головорез", "Goon"),
        "INFECTED" => text("Заражённый", "Infected"),
        "BLACK_DIVISION" => "Black Division",
        "RUAF" => text("ВС РФ", "RUAF"),
        "EVENT" => text("Событие", "Event"),
        "SMUGGLER" => text("Курьер", "Smuggler"),
        "UNKNOWN" => "—",
        v => v,
    }
}

fn killer_label(c: &crate::combat::Stats) -> Option<String> {
    let name = c.killer.as_ref()?;
    let role = c
        .killer_type
        .as_deref()
        .map(faction_label)
        .unwrap_or(text("Тип неизвестен", "Unknown type"));
    let estimate = if c.killer_type.is_some() && !c.killer_matched {
        "≈ "
    } else {
        ""
    };
    Some(format!("{name}  ·  {estimate}{role}"))
}

fn report_columns(r: &RaidRow) -> [Vec<(String, String)>; 2] {
    let mut rows = Vec::new();
    let mut xp = Vec::new();
    let c = r.combat.as_ref();
    if let Some(c) = c.filter(|_| r.outcome.as_deref() == Some("killed")) {
        if let Some(name) = &c.killer {
            rows.push((text("Убийца", "Killed by").into(), name.clone()));
            let label = if c.killer_matched {
                text("Тип по списку", "Type from list")
            } else {
                text("Предполагаемый тип", "Estimated type")
            };
            rows.push((
                label.into(),
                c.killer_type
                    .as_deref()
                    .map(faction_label)
                    .unwrap_or(text("Неизвестен", "Unknown"))
                    .into(),
            ));
        }
        if c.fatal_hit.is_some() {
            rows.push((
                text("Смертельное попадание", "Fatal hit").into(),
                crate::combat::body_label(c.fatal_hit.as_deref()).into(),
            ));
        }
    }
    let inferred = c.is_some_and(|s| s.headshots.is_none() && s.head_kills().is_some());
    rows.push((
        text("Уничтожено противников", "Enemies killed").to_owned(),
        kill_count(r),
    ));
    rows.push((text("Убито ЧВК", "PMC kills").to_owned(), pmc_kills(r)));
    for (name, n) in [
        (
            if inferred {
                text("Убийства в голову по списку", "Head kills from list")
            } else {
                text("Попадания в голову", "Headshots")
            },
            c.and_then(|c| c.headshots.or_else(|| c.head_kills())),
        ),
        (
            text("Урон по телу", "Body damage"),
            c.and_then(|c| c.damage),
        ),
        (
            text("Поглощено бронёй", "Absorbed by armor"),
            c.and_then(|c| c.armor_damage),
        ),
        (text("Выстрелов", "Shots"), c.and_then(|c| c.shots)),
        (text("Попаданий", "Hits"), c.and_then(|c| c.hits)),
        (
            text("Смертельных попаданий", "Fatal hits"),
            c.and_then(|c| c.fatal_hits),
        ),
    ] {
        rows.push((name.to_owned(), num(n)));
    }
    if let Some(c) = c {
        if let Some(bp) = c.accuracy_bp {
            rows.push((
                text("Общая точность (игра)", "Accuracy (game)").into(),
                format!(
                    "{} %",
                    format!("{:.2}", bp as f64 / 100.)
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .replace(".", text(",", "."))
                ),
            ));
        }
        if let (Some(h), Some(s)) = (c.hits, c.shots)
            && s > 0
        {
            rows.push((
                text("Попадания / выстрелы", "Hits / shots").into(),
                format!("{:.1} %", 100. * h as f64 / s as f64).replace(".", text(",", ".")),
            ));
        }
        if let Some(v) = c.meters {
            rows.push((
                text("Дистанция", "Distance").into(),
                format!("{} {}", grouped(v), text("м", "m")),
            ));
        }
        for &(key, ru, en) in crate::combat::EXTRA_STATS {
            if let Some(n) = c.extra_stats.get(key) {
                rows.push((text(ru, en).into(), grouped(*n)));
            }
        }
        for &(key, ru, en) in crate::combat::XP_FIELDS.iter().chain(&[(
            "discovery",
            "Бонус за исследование локации",
            "Location discovery bonus",
        )]) {
            if let Some(v) = c.xp_parts.get(key) {
                let sub = matches!(
                    key,
                    "eliminations"
                        | "headshots"
                        | "streak"
                        | "heavy_damage"
                        | "exit"
                        | "treatment"
                        | "food"
                        | "drink"
                        | "search"
                        | "items"
                );
                xp.push((
                    format!("{}{}", if sub { "   " } else { "" }, text(ru, en)),
                    if key == "bonus_pct" {
                        format!("+{v} %")
                    } else {
                        format!("{} XP", grouped(*v))
                    },
                ));
            }
        }
        for (name, value) in [
            (text("Тел обыскано", "Bodies searched"), c.bodies),
            (text("Сейфы", "Safes"), c.safes),
            (text("Оружие", "Weapons"), c.weapons),
            (text("Обвесы", "Mods"), c.mods),
            (text("Снаряжение", "Gear"), c.gear),
            (text("Переломы", "Fractures"), c.fractures),
        ] {
            if let Some(v) = value {
                rows.push((name.into(), grouped(v)));
            }
        }
        if let Some(v) = c.health_centi {
            rows.push((
                text("Восстановлено HP", "HP restored").into(),
                format!("{}{}{:02}", v / 100, text(",", "."), v % 100),
            ));
        }
        for line in c.faction_lines() {
            rows.push((line, String::new()));
        }
    }
    if xp.is_empty() {
        xp.push((
            text("Всего за рейд", "Raid total").into(),
            c.and_then(|v| v.xp)
                .map(|v| format!("{} XP", grouped(v)))
                .unwrap_or_else(|| "—".into()),
        ));
    }
    rows.push((
        text("Подготовка", "Preparation").into(),
        r.preparation.map(precise).unwrap_or_else(|| "—".into()),
    ));
    rows.push((
        text("Перезаходы", "Reconnects").into(),
        r.reconnects.to_string(),
    ));
    if let Some((ms, sent, received)) = r.network {
        rows.push(("RTT".into(), format!("{ms:.0} ms")));
        rows.push((
            text("Отправлено / получено", "Sent / received").into(),
            format!("{sent} / {received}"),
        ));
    }
    [rows, xp]
}
fn report_size(h: i32) -> usize {
    ((h - 350) / 30).max(1) as usize
}
fn report_pages(cols: &[Vec<(String, String)>; 2], w: i32, h: i32) -> usize {
    let [a, b] = cols.each_ref().map(|c| c.len().div_ceil(report_size(h)));
    if w < 710 { a + b } else { a.max(b) }
}
impl Journal {
    // Stats use whole pages. Kills use the index of the first visible row.
    pub(super) fn last_offset(&self, w: i32, h: i32) -> usize {
        let Some(i) = self.position() else { return 0 };
        let r = &self.raids[self.entries[i]];
        if self.show_stats {
            report_pages(&report_columns(r), w, h).saturating_sub(1)
        } else {
            let len = r.combat.as_ref().map_or(0, |c| c.victims.len());
            len.saturating_sub(kill_rows(w, h, len))
        }
    }
    pub(super) fn stop_kills(&mut self, window: HWND) {
        self.kill_wheel = 0;
        if self.kill_motion.take().is_some() {
            unsafe {
                KillTimer(window, KILL_TIMER);
            }
        }
    }
    pub(super) fn tick_kills(&mut self, window: HWND) {
        if let Some(m) = self.kill_motion {
            if m.finished() || self.detail.is_none() || self.settings_open || self.show_stats {
                self.kill_motion = None;
                unsafe {
                    KillTimer(window, KILL_TIMER);
                }
            }
            unsafe {
                InvalidateRect(window, ptr::null(), 0);
            }
        }
    }
    fn move_kills(&mut self, window: HWND, next: usize) {
        if next == self.detail_offset {
            return;
        }
        if !self.show_stats
            && motion_allowed()
            && (self.kill_motion.is_some()
                || unsafe { SetTimer(window, KILL_TIMER, 10, None) } != 0)
        {
            self.kill_motion = Some(scroll::Motion::toward(
                self.kill_motion,
                self.detail_offset as i32,
                next as i32,
            ));
        } else {
            self.stop_kills(window);
        }
        self.detail_offset = next;
        unsafe {
            InvalidateRect(window, ptr::null(), 0);
        }
    }
    pub(super) fn scroll_kills(&mut self, window: HWND, w: i32, h: i32, delta: i32) {
        let max = self.last_offset(w, h);
        if max == 0 {
            self.kill_wheel = 0;
            return;
        }
        self.kill_wheel += delta;
        let steps = self.kill_wheel / 120;
        self.kill_wheel %= 120;
        let next = self
            .detail_offset
            .saturating_add_signed(-steps as isize)
            .min(max);
        self.move_kills(window, next);
    }
    pub(super) fn cutoff(&self, period: isize) -> NaiveDate {
        match period {
            1 => self.today - Days::new(89),
            2 => self.season_start,
            3 => self.today - Days::new(6),
            4 => self.today,
            _ => self.today - Days::new(29),
        }
    }
    pub(super) fn role_matches(&self, r: &RaidRow) -> bool {
        self.mode == ARENA
            || self.role == 0
            || r.role.as_deref() == Some(["", "pmc", "scav"][self.role])
    }
    pub(super) fn account_layout(&self, w: i32, caption: &str, force: bool) {
        if !crate::windows::APP_SERVICES_ENABLED {
            // An available GitHub update remains next to Settings.
            place(self.update_button, w - 97, 7, 38, 36);
            return;
        }
        let width = if account_button_presentation(caption).1 {
            42
        } else {
            94
        };
        let left = w - 59 - width;
        place(self.site, left, 8, width, 34);
        place(self.update_button, left - 43, 7, 38, 36);
        if Self::sidebar(w) == 0 {
            place(self.profile, 245, 9, (left - 289).clamp(1, 122), 32);
        }
        layout_caption(self.site, caption, force);
    }

    pub(super) fn layout_journal(&self, w: i32, h: i32) {
        let left = Self::content_left(w);
        let side = Self::sidebar(w);
        let edge = ((w - 880) / 2).max(16);
        let cal = cal_w(w);
        place(self.home, 12, 0, 124, 50);
        place(self.settings, w - 54, 7, 40, 36);
        place(
            self.switch_design,
            (w - 256).max(245),
            8,
            (w - 392).clamp(70, 109),
            34,
        );
        place(self.period, w - 173, 63, 157, 170);
        for i in 0..3 {
            place(self.extra[i], left + i as i32 * 82, 64, 82, 32);
        }
        let mut x = left;
        for (i, &item) in self.modes.iter().enumerate() {
            let width = if w < 540 && self.has_arena {
                [90, 38, 78, 38, 47][i]
            } else {
                [98, 45, 91, 46, 54][i]
            };
            place(item, x, 104, width + 2, 30);
            x += width + 2;
        }
        place(
            self.extra[6],
            if side == 0 { w - 129 } else { 10 },
            if side == 0 { 104 } else { 100 },
            if side == 0 { 113 } else { side - 20 },
            30,
        );
        place(
            self.maps,
            10,
            135,
            (side - 20).max(1),
            (h - 145 - if self.sync { 40 } else { 0 }).max(1),
        );
        if side != 0 {
            place(self.profile, 10, h - 40, side - 20, 30);
        }
        unsafe {
            let list = self.rowsize[1];
            if SendMessageW(self.maps, LVM_GETIMAGELIST, LVSIL_SMALL as usize, 0) != list {
                SendMessageW(
                    self.maps,
                    LVM_SETIMAGELIST,
                    LVSIL_SMALL as usize,
                    list as LPARAM,
                );
            }
        }
        for i in 0..2 {
            place(
                self.extra[3 + i],
                left + cal - 65 + i as i32 * 27,
                151,
                26,
                25,
            );
        }
        for (i, &ctrl) in self.calendar.iter().enumerate() {
            let a = (i % 7) as i32;
            let step = cal - 22;
            place(
                ctrl,
                left + 11 + a * step / 7,
                202 + i as i32 / 7 * 25,
                (a + 1) * step / 7 - a * step / 7 - 3,
                22,
            );
        }
        place(self.all_days, w - 109, 151, 84, 26);
        place(self.history, left, 428, w - left - 16, h - 441);
        place(self.kills_tab, edge, 245, 102, 38);
        place(self.stats_tab, edge + 105, 245, 166, 38);
        place(self.nav[0], 136, 0, 105, 50);
        for i in 0..2 {
            let x = w - edge - 79 + i as i32 * 41;
            place(self.nav[i + 1], x, 64, 38, 32);
            place(self.extra[8 + i], x, 249, 38, 29);
        }
    }
    pub(super) fn extra_visibility(&self, force: bool) {
        unsafe {
            let parent = GetParent(self.history);
            let (w, h) = size(parent);
            let overview = !self.settings_open && self.detail.is_none();
            let paged = !self.settings_open && self.last_offset(w, h) > 0;
            for (i, &hwnd) in self.extra.iter().enumerate() {
                let visible = match i {
                    0..=2 => {
                        overview
                            && self.mode != ARENA
                            && !(self.range.editing && w - Self::content_left(w) < 625)
                    }
                    3 | 4 | 6 => overview,
                    5 => self.settings_open,
                    7 => false,
                    _ => paged,
                };
                ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
                layout_caption(
                    hwnd,
                    if i == 6 && w < 880 {
                        self.chosen.as_deref().map(label).unwrap_or(extra_label(i))
                    } else {
                        extra_label(i)
                    },
                    force,
                );
            }
            let account_label = if !crate::windows::APP_SERVICES_ENABLED {
                String::new()
            } else if self.demo {
                text("Войти", "Sign in").to_owned()
            } else {
                crate::app_auth::label()
            };
            self.account_layout(w, &account_label, force);
            for (i, &m) in self.modes.iter().enumerate() {
                layout_caption(m, mode_name(i), force);
            }
            let cutoff = self.calendar_floor();
            for (i, on) in [
                (3, self.month > cutoff),
                (
                    4,
                    self.month.month() != self.today.month()
                        || self.month.year() != self.today.year(),
                ),
            ] {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    self.extra[i],
                    i32::from(on),
                );
            }
        }
    }
    pub(super) fn extra_command(&mut self, window: HWND, id: u16) {
        unsafe {
            match id {
                ROLE..=172 => {
                    if self.role == (id - ROLE) as usize {
                        return;
                    }
                    self.role = (id - ROLE) as usize;
                    if !self.demo {
                        crate::windows::save_journal_filters(self.role, self.base_mode);
                    }
                }
                EARLIER | LATER => {
                    self.month = if id == EARLIER {
                        self.month - chrono::Months::new(1)
                    } else {
                        self.month + chrono::Months::new(1)
                    };
                }
                ABOUT => {
                    show_message(
                        window,
                        text(
                            "Tarkov Stats\nNamsr · tarkovstats.ru\n\nРейды и время — локальные логи игры и экраны итогов. ≈ означает оценку по логам, включая возможное наблюдение. Имена и попадания распознаются локально и могут содержать ошибки.\n\nОбмен статистикой отключается в настройках. Подробности и обработка временных ID — в PRIVACY.md в папке приложения.\n\nКод проекта — MIT. Сторонние материалы — отдельно.\n\n11 миниатюр из SVG-карт The Hideout (Tarkov.dev): уменьшены, цвета приглушены. CC BY-NC-SA 4.0.\nhttps://github.com/the-hideout/tarkov-dev-svg-maps\nhttps://creativecommons.org/licenses/by-nc-sa/4.0/\n\nЛедокол и Лабиринт — отдельные растровые тайлы Tarkov.dev, лицензия SVG-атласа не подтверждает права на них. Подробные источники и лицензия: Map-Thumbnails-License.md.",
                            "Tarkov Stats\nNamsr · tarkovstats.ru\n\nLocal game logs and results screens. ≈ marks log estimates that may include spectating. Names and hits are read locally and can contain errors.\n\nSharing can be disabled in Settings. See PRIVACY.md in the application folder for details, including temporary identifiers.\n\nProject code — MIT. Third-party materials have separate terms.\n\n11 thumbnails adapted from The Hideout SVG maps (Tarkov.dev): reduced and desaturated. CC BY-NC-SA 4.0.\nhttps://github.com/the-hideout/tarkov-dev-svg-maps\nhttps://creativecommons.org/licenses/by-nc-sa/4.0/\n\nIcebreaker and Labyrinth are separate Tarkov.dev raster tiles, the SVG atlas license does not establish their rights. Detailed sources and license: Map-Thumbnails-License.md.",
                        ),
                        MB_ICONINFORMATION,
                    );
                    return;
                }
                MAP_PICK => {
                    if size(window).0 >= 880 {
                        self.chosen = None;
                    } else {
                        let menu = CreatePopupMenu();
                        if menu.is_null() {
                            return;
                        }
                        let brush = CreateSolidBrush(PANEL);
                        SetMenuInfo(
                            menu,
                            &MENUINFO {
                                cbSize: size_of::<MENUINFO>() as u32,
                                fMask: MIM_BACKGROUND,
                                hbrBack: brush,
                                ..Default::default()
                            },
                        );
                        let choices = std::iter::once(extra_label(6).to_owned()).chain(
                            self.ranked_maps
                                .iter()
                                .map(|(m, n)| format!("{}    {n}", label(m))),
                        );
                        for (i, title) in choices.enumerate() {
                            let mut title = wide(&title);
                            let item = MENUITEMINFOW {
                                cbSize: size_of::<MENUITEMINFOW>() as u32,
                                fMask: MIIM_ID | MIIM_FTYPE | MIIM_STRING | MIIM_DATA,
                                fType: MFT_OWNERDRAW,
                                wID: i as u32 + 1,
                                dwItemData: self.font as usize,
                                dwTypeData: title.as_mut_ptr(),
                                ..Default::default()
                            };
                            InsertMenuItemW(menu, i as u32, 1, &item);
                        }
                        let mut r = RECT::default();
                        GetWindowRect(self.extra[6], &mut r);
                        let v = TrackPopupMenu(
                            menu,
                            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_NOANIMATION,
                            r.right,
                            r.bottom,
                            0,
                            window,
                            ptr::null(),
                        );
                        DestroyMenu(menu);
                        DeleteObject(brush);
                        if v == 0 {
                            return;
                        }
                        self.chosen = self.ranked_maps.get((v - 2) as usize).map(|v| v.0.clone());
                    }
                }
                KPREV | KNEXT => {
                    let (w, h) = size(window);
                    let pages = self.last_offset(w, h) + 1;
                    let step = if self.show_stats {
                        1
                    } else {
                        per_page(w, h - 12)
                    };
                    self.kill_wheel = 0;
                    let next = if id == KPREV {
                        self.detail_offset.saturating_sub(step)
                    } else {
                        (self.detail_offset + step).min(pages.saturating_sub(1))
                    };
                    self.move_kills(window, next);
                    return;
                }
                _ => return,
            }
            self.filter(window);
        }
    }
    pub(super) fn tick(&mut self, window: HWND) {
        unsafe {
            if let Some(t) = self.xp_animation {
                if t.elapsed().as_millis() >= XP_DURATION_MS {
                    self.xp_animation = None;
                    KillTimer(window, 4);
                }
                InvalidateRect(window, ptr::null(), 0);
            }
        }
    }
    pub(super) fn day_tip(&mut self, window: HWND, i: usize, show: bool) {
        unsafe {
            if !show && self.hover != Some(i) {
                return;
            }
            let idx = if show
                && self
                    .calendar
                    .get(i)
                    .is_some_and(|h| IsWindowVisible(*h) != 0)
            {
                Some(i)
            } else {
                None
            };
            if idx == self.hover && IsWindowVisible(self.extra[7]) != 0 {
                return;
            }
            self.hover = idx;
            let tip = self.extra[7];
            ShowWindow(tip, SW_HIDE);
            if let Some(i) = idx
                && let Some(s) = self.calendar_counts.get(&self.day_at(i))
            {
                let count = s.counts.iter().filter(|v| **v > 0).count() as i32;
                if count == 0 {
                    return;
                }
                let mut r = RECT::default();
                GetWindowRect(self.calendar[i], &mut r);
                let mut origin = POINT::default();
                ClientToScreen(window, &mut origin);
                let tw = px(count * 54 + 12);
                SetWindowPos(
                    tip,
                    HWND_TOP,
                    ((r.left + r.right - tw) / 2 - origin.x)
                        .clamp(0, (px(size(window).0) - tw).max(0)),
                    r.top - origin.y - px(40),
                    tw,
                    px(36),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                InvalidateRect(tip, ptr::null(), 0);
            }
        }
    }

    pub(super) fn update_filter_motion(&mut self, window: HWND) {
        let now = ([self.role, self.mode], self.selected_day);
        let Some((prev, day)) = self.filters.previous.replace(now) else {
            return;
        };
        if (prev, day) == now {
            if !self.range.animate {
                self.filters.day_changed = false;
            }
            return;
        }
        let f = &mut self.filters;
        if self.settings_open
            || self.detail.is_some()
            || !motion_allowed()
            || unsafe { SetTimer(window, FILTER_TIMER, 12, None) } == 0
        {
            f.started = None;
            f.from = [None; 2];
            f.day_changed = false;
            unsafe {
                KillTimer(window, FILTER_TIMER);
            }
            return;
        }
        for (i, controls) in [&self.extra[..3], &self.modes[..]].into_iter().enumerate() {
            f.from[i] = (prev[i] != now.0[i] || f.from[i].is_some())
                .then(|| slide(f.from[i], segment(controls, prev[i]), f.progress));
        }
        f.started = Some(std::time::Instant::now());
        f.progress = 0.;
        f.day_changed = self.range.animate && day != self.selected_day;
        f.old_day = day;
    }
    pub(super) fn tick_filters(&mut self, window: HWND) {
        let Some(start) = self.filters.started else {
            return;
        };
        let t = (start.elapsed().as_secs_f32() / 0.23).min(1.);
        self.filters.progress = 1. - (1. - t).powi(3);
        for (i, controls) in [&self.extra[..3], &self.modes[..]].into_iter().enumerate() {
            if self.filters.from[i].is_some() {
                for &h in controls {
                    unsafe {
                        InvalidateRect(h, ptr::null(), 0);
                    }
                }
            }
        }
        if self.filters.day_changed {
            for (i, &h) in self.calendar.iter().enumerate() {
                let d = Some(self.day_at(i));
                if d == self.selected_day || d == self.filters.old_day {
                    unsafe {
                        InvalidateRect(h, ptr::null(), 0);
                    }
                }
            }
        }
        if t >= 1. {
            self.filters.started = None;
            self.filters.from = [None; 2];
            self.filters.day_changed = false;
            unsafe {
                KillTimer(window, FILTER_TIMER);
            }
        }
    }
    pub(super) fn draw_filter(&self, dc: &Canvas, r: RECT, id: u16, focus: bool, hot: bool) {
        let role = id >= ROLE;
        let (group, controls, active, index) = if role {
            (0, &self.extra[..3], self.role, (id - ROLE) as usize)
        } else {
            (1, &self.modes[..], self.mode, (id - MODE) as usize)
        };
        let end = if role {
            2
        } else if self.has_arena {
            4
        } else {
            3
        };
        let (x, _) = segment(controls, index);
        let (l, right) = slide(
            self.filters.from[group],
            segment(controls, active),
            self.filters.progress,
        );
        let track = 0x171814;
        fill(dc, &r, BACKGROUND);
        rounded(
            dc,
            rect(
                if index == 0 { 0 } else { -10 },
                0,
                r.right + if index == end { 0 } else { 10 },
                r.bottom,
            ),
            track,
            track,
            14,
        );
        if hot && index != active {
            rounded(
                dc,
                rect(2, 2, r.right - 2, r.bottom - 2),
                BORDER,
                BORDER,
                10,
            );
        }
        if right > x && l < x + r.right {
            rounded(
                dc,
                rect(l - x + 2, 2, right - x - 2, r.bottom - 2),
                0x374522,
                0x374522,
                11,
            );
        }
        dc.text(
            if role {
                extra_label(index)
            } else {
                mode_name(index)
            },
            r,
            self.small,
            if index == active {
                0xc7f8a7
            } else if hot {
                TEXT
            } else {
                MUTED
            },
            true,
        );
        if focus {
            fill(
                dc,
                &rect(r.right / 2 - 8, r.bottom - 3, r.right / 2 + 8, r.bottom - 1),
                MINT,
            );
        }
    }
    pub(super) fn draw_date(&self, dc: &Canvas, r: RECT, day: NaiveDate, focus: bool) {
        fill(dc, &r, PANEL);
        let stat = self.calendar_counts.get(&day).copied().unwrap_or_default();
        let span = self
            .range
            .drag
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (a.min(b), a.max(b)))
            .or_else(|| self.custom_span());
        let active = span.is_some_and(|(a, b)| day == a || day == b);
        let inside = span.is_some_and(|(a, b)| a < day && day < b);
        let bg = if stat.raids > 0 {
            let c = stat.color();
            if c == MISSING { 0x9a8bef } else { c }
        } else if active || inside {
            0xb4dec0
        } else {
            PANEL
        };
        let animated = self.filters.day_changed && self.range.drag.is_none();
        let progress = if animated && active {
            self.filters.progress
        } else if animated && self.filters.old_day == Some(day) {
            1. - self.filters.progress
        } else {
            f32::from(active)
        };
        // Keep the text layout fixed while both edges move about the same center.
        let margin = (r.right - r.bottom).max(0) as f32 * progress * 0.5;
        render::date_shape(dc, r, bg, margin, progress);
        if inside || focus {
            let inset = margin.round() as i32;
            fill(
                dc,
                &rect(inset + 4, r.bottom - 3, r.right - inset - 4, r.bottom - 1),
                if bg == PANEL { MINT } else { BACKGROUND },
            );
        }
        dc.day_number(
            &day.day().to_string(),
            r,
            self.small,
            if bg == PANEL { 0x939393 } else { BACKGROUND },
        );
    }
    pub(super) fn draw_extra(
        &self,
        dc: &Canvas,
        r: RECT,
        id: u16,
        focus: bool,
        hot: bool,
        off: bool,
    ) -> bool {
        if id == TIP {
            rounded(dc, r, 0x211e1d, 0x555555, 8);
            if let Some(i) = self.hover
                && let Some(s) = self.calendar_counts.get(&self.day_at(i))
            {
                let mut x = 6;
                for (i, &n) in s.counts.iter().enumerate() {
                    if n == 0 {
                        continue;
                    }
                    if x > 6 {
                        fill(dc, &rect(x, 8, x + 1, 28), BORDER);
                    }
                    dc.text(
                        SYMBOLS[i],
                        rect(x, 0, x + 28, 36),
                        self.heading,
                        INK[i],
                        true,
                    );
                    dc.text(
                        &n.to_string(),
                        rect(x + 26, 0, x + 52, 36),
                        self.heading,
                        INK[i],
                        true,
                    );
                    x += 54;
                }
            }
            return true;
        }
        if matches!(id, HOME | RAID_TAB) {
            let on = !self.settings_open && (self.detail.is_some() == (id == RAID_TAB));
            let fg = if off {
                0x666666
            } else if on {
                MINT
            } else {
                TEXT
            };
            let bg = if on {
                0x20291a
            } else if hot {
                BORDER
            } else {
                PANEL
            };
            fill(dc, &r, bg);
            render::tab_icon(dc, id == HOME, fg, bg);
            dc.text(
                if id == HOME {
                    text("Журнал", "Journal")
                } else {
                    text("Рейд", "Raid")
                },
                rect(34, 0, r.right - 7, r.bottom),
                self.heading,
                fg,
                true,
            );
            if on {
                fill(dc, &rect(0, r.bottom - 2, r.right, r.bottom), MINT);
            }
            if focus {
                frame(dc, &r, TEXT);
            }
            return true;
        }
        if !matches!(id, ROLE..=KNEXT | SITE | SETTINGS | PREV | NEXT | ALL_DAYS) {
            return false;
        }
        let active = id == MAP_PICK && self.chosen.is_none();
        let base = if matches!(id, EARLIER | LATER | SETTINGS | SITE | ALL_DAYS | MAP_PICK) {
            PANEL
        } else {
            BACKGROUND
        };
        fill(dc, &r, base);
        if active || hot {
            rounded(dc, r, if active { 0x211f14 } else { BORDER }, base, 6);
        }
        let c = if off {
            0x555555
        } else if active || id == ALL_DAYS {
            MINT
        } else {
            TEXT
        };
        if id == SETTINGS {
            render::gear(
                dc,
                20.,
                18.,
                if self.settings_open { MINT } else { c },
                if hot { BORDER } else { base },
            );
        } else {
            let (site_title, site_icon) = if id == SITE {
                let mut value = [0u16; 64];
                let n = unsafe { GetWindowTextW(self.site, value.as_mut_ptr(), value.len() as i32) }
                    .max(0) as usize;
                account_button_presentation(&String::from_utf16_lossy(&value[..n]))
            } else {
                (String::new(), false)
            };
            let title = match id {
                SITE => site_title,

                ABOUT => "?".into(),
                EARLIER | KPREV => "‹".into(),
                LATER | KNEXT => "›".into(),
                PREV => "↑".into(),
                NEXT => "↓".into(),
                ALL_DAYS => text("Все дни  ×", "All days ×").into(),
                MAP_PICK => {
                    if r.right < 150 {
                        format!(
                            "{}  ▾",
                            self.chosen.as_deref().map(label).unwrap_or(extra_label(6))
                        )
                    } else {
                        format!(
                            "{}     {}",
                            extra_label(6),
                            self.ranked_maps.iter().map(|m| m.1).sum::<u32>()
                        )
                    }
                }
                _ => extra_label((id - ROLE) as usize).into(),
            };
            if id == SITE && site_icon {
                render::user_icon(dc, 21., 17., c, if hot { BORDER } else { base });
                if focus {
                    frame(dc, &r, TEXT);
                }
                return true;
            }
            dc.text(
                &title,
                r,
                if matches!(
                    id,
                    EARLIER | LATER | PREV | NEXT | KPREV | KNEXT | ABOUT | SETTINGS
                ) {
                    self.heading
                } else {
                    self.small
                },
                c,
                true,
            );
        }
        if focus {
            frame(dc, &r, TEXT);
        }
        true
    }
    pub(super) fn dashboard(&self, dc: &Canvas, w: i32, h: i32) {
        let l = Self::content_left(w);
        let side = Self::sidebar(w);
        let cw = cal_w(w);
        let split = l + cw;
        let right = w - 16;
        let s = self.summary[0];
        let draw = |v: &str, x, y, f, c, width| draw_text(dc, v, x, y, f, c, width);
        if side > 0 {
            fill(dc, &rect(0, 51, side, h), PANEL);
            fill(dc, &rect(side, 51, side + 1, h), BORDER);
            draw(text("Карты", "Maps"), 18, 67, self.heading, TEXT, 145);
        }
        if self.mode == ARENA {
            draw("Arena", l, 69, self.heading, TEXT, 110);
        }
        rounded(dc, rect(l, 143, right, 360), PANEL, BORDER, 12);
        fill(dc, &rect(split, 157, split + 1, 345), BORDER);
        draw(
            &format!("{} {}", month(self.month), self.month.year()),
            l + 12,
            153,
            self.font,
            TEXT,
            cw - 80,
        );
        for (i, v) in [
            text("Пн", "Mo"),
            text("Вт", "Tu"),
            text("Ср", "We"),
            text("Чт", "Th"),
            text("Пт", "Fr"),
            text("Сб", "Sa"),
            text("Вс", "Su"),
        ]
        .iter()
        .enumerate()
        {
            let a = i as i32;
            dc.text(
                v,
                rect(
                    l + 11 + a * (cw - 22) / 7,
                    178,
                    l + 8 + (a + 1) * (cw - 22) / 7,
                    199,
                ),
                self.small,
                MUTED,
                true,
            );
        }
        let area = right - split;
        let compact = area < 350;
        let heading = match self.custom_span() {
            Some((a, b)) if a != b => format!("{}–{}", a.format("%d.%m"), b.format("%d.%m")),
            Some((a, _)) => a.format("%d.%m.%Y").to_string(),
            _ => text("За период", "Period totals").into(),
        };
        draw(&heading, split + 12, 153, self.heading, TEXT, area - 101);
        let approx = if s.approx { "≈ " } else { "" };
        let kills = s.kills_label();
        let kd = s.kd();
        let coverage = if s.kd_raids > 0 && s.kd_raids < s.raids {
            format!("K/D · {}/{}", s.kd_raids, s.raids)
        } else {
            "K/D".into()
        };
        let total = if s.timed == 0 {
            "—".into()
        } else {
            format!("{approx}{}", precise(s.seconds))
        };
        let avg = self.median_seconds.map_or_else(
            || "—".into(),
            |seconds| format!("{approx}{}", precise(seconds)),
        );
        let arena = self.mode == ARENA;
        let metrics = [
            (self.games(), s.raids.to_string()),
            (self.metric_label(compact), self.metric(s)),
            (
                if arena {
                    text("В матчах", "Match time")
                } else {
                    text("В рейдах", "Raid time")
                },
                total,
            ),
            (text("Убийства", "Kills"), kills),
            (coverage.as_str(), kd),
            (text("В среднем", "Average"), avg),
        ];
        let visible = if arena {
            &[0, 1, 2, 5][..]
        } else {
            &[0, 1, 2, 3, 4, 5][..]
        };
        let cols = if compact || arena { 2 } else { 3 };
        let step = (area - 16) / cols;
        // A long duration should not shift one value off the common baseline.
        let value_font =
            if compact || step < 143 || visible.iter().any(|&i| metrics[i].1.chars().count() > 7) {
                self.heading
            } else {
                self.bold
            };
        for (i, &index) in visible.iter().enumerate() {
            let (k, v) = &metrics[index];
            let x = split + 12 + (i as i32 % cols) * step;
            let y = if compact {
                181 + i as i32 / cols * 44
            } else {
                186 + i as i32 / cols * 62
            };
            draw(k, x, y, self.small, MUTED, step);
            let top = y + if compact { 18 } else { 20 };
            dc.baseline_text(
                v,
                rect(x, top, x + step, top + 44),
                value_font,
                if i == 1 && self.mode != ARENA && s.wins + s.losses > 0 {
                    if s.wins > s.losses {
                        MINT
                    } else if s.wins == s.losses {
                        ORANGE
                    } else {
                        RED
                    }
                } else {
                    TEXT
                },
                top + if value_font == self.heading { 17 } else { 31 },
            );
        }
        if !arena {
            let x = split + 12;
            let col = (area - 16) / 2;
            let y = if compact { 313 } else { 310 };
            for (i, (caption, count)) in [
                (text("K/D ЧВК", "PMC K/D"), s.kd_pmc),
                (text("K/D не ЧВК", "Other K/D"), s.kd_other),
            ]
            .into_iter()
            .enumerate()
            {
                let v = s.faction_kd(count);
                let left = x + i as i32 * col;
                if compact {
                    draw(caption, left, y, self.small, MUTED, col);
                    draw(
                        &v,
                        left,
                        y + 18,
                        self.heading,
                        if i == 0 { MINT } else { ORANGE },
                        col,
                    );
                } else {
                    let baseline = y + 14;
                    dc.baseline_text(
                        caption,
                        rect(left, y, left + 81, y + 24),
                        self.small,
                        MUTED,
                        baseline,
                    );
                    dc.baseline_text(
                        &v,
                        rect(left + 89, y, left + col, y + 24),
                        self.heading,
                        if i == 0 { MINT } else { ORANGE },
                        baseline,
                    );
                }
            }
            if !compact && s.kd_raids > 0 {
                let unknown = s.kd_kills.saturating_sub(s.kd_pmc + s.kd_other);
                draw(
                    &format!(
                        "{} {}   ·   {} {}",
                        text("Смертей", "Deaths"),
                        s.kd_deaths,
                        text("Без фракции", "Unclassified"),
                        unknown
                    ),
                    x,
                    334,
                    self.small,
                    MUTED,
                    area - 18,
                );
            }
        }
        draw(text("История", "History"), l, 373, self.heading, TEXT, 105);
        if self.mode != ARENA && self.selected_day.is_none() && right - l > 570 {
            let quick = |s: Stats| {
                format!(
                    "{} · {} · K/D {}",
                    s.raids,
                    self.metric(s),
                    if s.kd_deaths > 0 && s.kd_raids < s.raids {
                        format!("{} ({}/{})", s.kd(), s.kd_raids, s.raids)
                    } else {
                        s.kd()
                    }
                )
            };
            draw(
                &format!(
                    "{}  {}     {}  {}",
                    text("Сегодня", "Today"),
                    quick(self.summary[2]),
                    text("7 дней", "7 days"),
                    quick(self.summary[1])
                ),
                l + 100,
                375,
                self.small,
                MUTED,
                right - l - 225,
            );
        }
        let space = dip(list_width_px(self.history));
        if arena && space >= 665 {
            let xs = col_x(space);
            for (i, caption) in [
                (0, text("Начало", "Start")),
                (1, text("Карта", "Map")),
                (3, text("Смерти", "Deaths")),
                (4, text("Время", "Time")),
            ] {
                draw(caption, l + xs[i], 403, self.small, MUTED, space - xs[i]);
            }
        } else if space >= 665 {
            let xs = col_x(space);
            for (i, k) in [
                text("Начало", "Start"),
                text("Карта", "Map"),
                text("Персонаж", "Role"),
                text("Исход", "Result"),
                text("Время", "Time"),
                text("Убито", "Kills"),
            ]
            .iter()
            .enumerate()
            {
                draw(
                    k,
                    l + xs[i],
                    403,
                    self.small,
                    MUTED,
                    xs.get(i + 1).copied().unwrap_or(space) - xs[i],
                );
            }
        } else {
            draw(
                if arena {
                    text(
                        "Начало и карта     ·     Смерти     ·     Время",
                        "Start and map     ·     Deaths     ·     Time",
                    )
                } else {
                    text(
                        "Начало и карта     ·     Исход     ·     Время     ·     Убито",
                        "Start and map     ·     Result     ·     Time     ·     Kills",
                    )
                },
                l + 6,
                403,
                self.small,
                MUTED,
                space - 10,
            );
        }
        fill(dc, &rect(l, 426, right, 427), BORDER);
        let filtered = self.chosen.is_some()
            || self.selected_day.is_some()
            || self.mode != 0
            || self.role != 0
            || self.navigation.period != 0;
        match history_hint(
            self.entries.len(),
            self.raids.len(),
            self.history_ready,
            filtered,
        ) {
            HistoryHint::None => (),
            HistoryHint::FirstRaid => dc.text(
                text("Сыграйте свой первый рейд", "Play your first raid"),
                rect(l + 8, 427, right - 8, (h - 13).max(428)),
                self.font,
                0x848582,
                true,
            ),
            HistoryHint::Filtered => dc.text(
                if arena {
                    text(
                        "Нет матчей по выбранным фильтрам",
                        "No matches for these filters",
                    )
                } else {
                    text(
                        "Нет рейдов по выбранным фильтрам",
                        "No raids match these filters",
                    )
                },
                rect(l, 441, right, 510),
                self.font,
                MUTED,
                true,
            ),
        }
    }
    pub(super) fn history_row(
        &self,
        dc: &Canvas,
        row: RECT,
        w: i32,
        r: &RaidRow,
        start: DateTime<Local>,
        idx: usize,
        hover: bool,
    ) {
        let focused = unsafe {
            GetFocus() == self.history
                && SendMessageW(self.history, LVM_GETITEMSTATE, idx, LVIS_FOCUSED as isize) != 0
        };
        let shade = match outcome_index(r) {
            Some(3) => MISSING,
            Some(n) => INK[n],
            None => MUTED,
        };
        fill(dc, &row, if hover { scroll::tint(shade) } else { PANEL });
        if hover || focused {
            fill(
                dc,
                &rect(0, row.top, 3, row.bottom),
                if hover { shade } else { TEXT },
            );
        }
        if focused {
            frame(dc, &row, MUTED);
        }
        fill(dc, &rect(0, row.bottom - 1, w, row.bottom), BORDER);
        let y = (row.top + row.bottom) / 2;
        let narrow = w < 665;
        let xs = if narrow {
            [8, 103, 103, 8, w - 143, w - 49]
        } else {
            col_x(w)
        };
        let draw = |v: &str, x, y, c, width| draw_text(dc, v, x, y, self.small, c, width);
        let time = start
            .format(if self.single_day().is_some() {
                "%H:%M"
            } else {
                "%d.%m  %H:%M"
            })
            .to_string();
        let top = if narrow { y - 22 } else { y - 9 };
        draw(&time, xs[0], top, MUTED, xs[1] - xs[0]);
        let mut x = xs[1];
        if let Some(i) = TILE_MAPS.iter().position(|m| *m == r.map) {
            if narrow {
                dc.map(i, x, top, 24);
                x += 29;
            } else {
                dc.map(i, x, y - 12, 32);
                x += 39;
            }
        }
        draw(
            label(&r.map),
            x,
            top,
            TEXT,
            if r.arena.is_some() {
                if narrow { w - x - 18 } else { xs[3] - x - 6 }
            } else if narrow {
                xs[4] - x
            } else {
                xs[2] - x - 6
            },
        );
        let result_y = if narrow { y + 1 } else { top };
        if let Some(m) = &r.arena {
            let deaths = if narrow {
                format!("{}: {}", text("Смерти", "Deaths"), m.deaths)
            } else {
                m.deaths.to_string()
            };
            draw(&deaths, xs[3], result_y, TEXT, xs[4] - xs[3]);
            draw(&duration_label(r), xs[4], result_y, TEXT, w - xs[4] - 16);
            return;
        }
        if narrow {
            draw(
                &format!("{} · {}", role_label(r), mode_label(r)),
                xs[4],
                top,
                MUTED,
                136,
            );
        } else {
            draw(role_label(r), xs[2], top, MUTED, xs[3] - xs[2]);
        }
        let (icon, c) = outcome_index(r)
            .map(|i| (SYMBOLS[i], INK[i]))
            .unwrap_or(("", MUTED));
        let result = format!("{icon}  {}", result_label(r));
        draw(&result, xs[3], result_y, c, xs[4] - xs[3] - 2);
        draw(&duration_label(r), xs[4], result_y, TEXT, xs[5] - xs[4]);
        draw(&kill_count(r), xs[5], result_y, TEXT, w - xs[5] - 13);
    }

    pub(super) fn paint_details(&self, dc: &Canvas, w: i32, h: i32, i: usize) {
        let r = &self.raids[self.entries[i]];
        let edge = ((w - 880) / 2).max(16);
        let x = edge;
        let a = w - 2 * edge;
        let draw = |v: &str, l, y, f, c, width| draw_text(dc, v, x + l, y, f, c, width);
        draw(
            &format!("{} / {}", i + 1, self.entries.len()),
            a - 173,
            70,
            self.font,
            MUTED,
            90,
        );
        let start = DateTime::parse_from_rfc3339(&r.started_at)
            .map(|d| {
                d.with_timezone(&Local)
                    .format("%d.%m.%Y   %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        let c = r.combat.as_ref();
        if r.outcome.as_deref() == Some("killed")
            && let Some(s) = c
            && let Some(mut killer) = killer_label(s)
        {
            if a >= 680
                && let Some(part) = s.fatal_hit.as_deref()
            {
                killer.push_str("  ·  ");
                killer.push_str(crate::combat::body_label(Some(part)));
            }
            draw(
                &format!("{}  {killer}", text("Убийца", "Killed by")),
                0,
                70,
                self.font,
                RED,
                a - 182,
            );
        }
        let party = match r.in_party {
            Some(true) => text("В группе", "Party"),
            Some(false) => text("Соло", "Solo"),
            None => text("Группа —", "Party —"),
        };
        let meta = format!(
            "{start}   {}   {}   {party}   {}",
            mode_label(r),
            role_label(r),
            duration_label(r)
        );
        let wide = a >= 770;
        draw(
            label(&r.map),
            0,
            103,
            self.bold,
            TEXT,
            if wide { a - 493 } else { a - 138 },
        );
        draw(
            &meta,
            if wide { a - 487 } else { 0 },
            if wide { 114 } else { 138 },
            self.small,
            MUTED,
            if wide { 393 } else { a },
        );
        draw(
            result_label(r),
            a - 93,
            114,
            self.font,
            outcome_index(r).map_or(MUTED, |n| INK[n]),
            93,
        );
        let xp = c.and_then(|v| v.xp);
        let progress = c
            .and_then(|v| v.progress.as_ref())
            .filter(|_| r.role.as_deref() != Some("scav"));
        let level = progress.map(|p| p.level).or_else(|| {
            c.and_then(|c| c.pmc_level)
                .filter(|_| r.role.as_deref() == Some("pmc"))
        });
        let from = 45;
        let to = a - 45;
        let at = |bp: u32| from + ((to - from) as i64 * bp.min(10000) as i64 / 10000) as i32;
        let mut end = progress.map_or(a / 2, |p| at(p.after_bp));
        let y = if wide { 178 } else { 188 };
        draw(&num(level), 0, y - 13, self.bold, TEXT, 45);
        draw(
            &num(level.and_then(|l| l.checked_add(1))),
            to + 8,
            y - 13,
            self.bold,
            TEXT,
            45,
        );
        fill(dc, &rect(x + from, y, x + to, y + 12), BORDER);
        if let Some(p) = progress {
            let start = at(p.before_bp).min(end);
            end = self.xp_animation.map_or(end, |t| {
                let elapsed = (t.elapsed().as_secs_f32() * 1000. / XP_DURATION_MS as f32).min(1.);
                start + ((end - start) as f32 * (1. - (1. - elapsed).powi(3))).round() as i32
            });
            if start > from {
                fill(dc, &rect(x + from, y, x + start, y + 12), 0xa4aaa7);
            }
            if end > start {
                fill(dc, &rect(x + start, y, x + end, y + 12), GREEN);
            }
            fill(dc, &rect(x + end - 1, y - 4, x + end + 1, y + 16), TEXT);
            draw(
                &format!("{}   {}", text("Опыт", "XP"), grouped(p.total)),
                from,
                y + 20,
                self.small,
                MUTED,
                a / 2 - from,
            );
            draw(
                &format!(
                    "{}   {} XP",
                    text("Осталось", "Remaining"),
                    grouped(p.remaining)
                ),
                (to - 158).max(a / 2),
                y + 20,
                self.small,
                MUTED,
                170,
            );
        } else {
            draw(
                text(
                    "Нет данных о прогрессе уровня",
                    "Level progress unavailable",
                ),
                from,
                y + 20,
                self.small,
                MUTED,
                to - from,
            );
        }
        let gain = (end - 70).clamp(0, a - 140);
        dc.text(
            &xp.map(|n| format!("+{} XP", grouped(n)))
                .unwrap_or_else(|| "XP —".into()),
            rect(x + gain, y - 30, x + gain + 140, y - 5),
            self.heading,
            if xp.is_some() { GREEN } else { MUTED },
            true,
        );
        fill(dc, &rect(x, 283, x + a, 284), BORDER);
        let pages = self.last_offset(w, h) + 1;
        let page = self.detail_offset.min(pages.saturating_sub(1));
        if pages > 1 {
            let indicator = if !self.show_stats {
                let len = c.map_or(0, |v| v.victims.len());
                format!(
                    "{}–{} {} {}",
                    page + 1,
                    (page + kill_rows(w, h, len)).min(len),
                    text("из", "of"),
                    len
                )
            } else {
                format!("{} / {}", page + 1, pages)
            };
            let width = (a - 365).clamp(0, 112);
            if width > 0 {
                draw(&indicator, a - 82 - width, 254, self.small, MUTED, width);
            }
        }
        if self.show_stats {
            let columns = report_columns(r);
            let n = report_size(h);
            let narrow = w < 710;
            let split = columns[0].len().div_ceil(n);
            for (j, rows) in columns.iter().enumerate() {
                if narrow && j != usize::from(page >= split) {
                    continue;
                }
                let offset = if narrow && j == 1 { page - split } else { page };
                let width = if narrow { a } else { (a - 26) / 2 };
                let left = if narrow { 0 } else { j as i32 * (width + 26) };
                if offset * n >= rows.len() {
                    continue;
                }
                draw(
                    if j == 0 {
                        text("Боевая статистика", "Combat statistics")
                    } else {
                        text("Начисление опыта", "XP breakdown")
                    },
                    left,
                    296,
                    self.heading,
                    TEXT,
                    width,
                );
                for (i, (key, value)) in rows.iter().skip(offset * n).take(n).enumerate() {
                    let y = 331 + i as i32 * 30;
                    let vv = if value.is_empty() {
                        0
                    } else if j == 0
                        && offset == 0
                        && i < 3
                        && r.outcome.as_deref() == Some("killed")
                        && c.is_some_and(|s| s.killer.is_some())
                    {
                        (width - 171).clamp(125, 196)
                    } else if value.chars().count() > 12 {
                        145
                    } else {
                        92
                    };
                    draw(
                        key,
                        left,
                        y,
                        self.small,
                        if key.starts_with(' ') { MUTED } else { TEXT },
                        width - vv,
                    );
                    draw(
                        value,
                        left + width - vv,
                        y,
                        self.small,
                        if value.ends_with("XP") { GREEN } else { TEXT },
                        vv,
                    );
                    fill(
                        dc,
                        &rect(x + left, y + 24, x + left + width, y + 25),
                        BORDER,
                    );
                }
            }
        } else {
            let mut metrics = if a >= 600 {
                vec![
                    (text("Убийства", "Kills"), kill_count(r)),
                    (text("Убито ЧВК", "PMC kills"), pmc_kills(r)),
                ]
            } else {
                vec![(
                    text("Убийства / ЧВК", "Kills / PMC"),
                    format!("{} / {}", kill_count(r), pmc_kills(r)),
                )]
            };
            metrics.extend([
                (
                    text("В голову", "Headshots"),
                    num(c.and_then(|v| v.headshots.or_else(|| v.head_kills()))),
                ),
                (text("Урон", "Damage"), num(c.and_then(|v| v.damage))),
                (
                    text("Попадания", "Hits"),
                    format!(
                        "{} / {}",
                        num(c.and_then(|v| v.hits)),
                        num(c.and_then(|v| v.shots))
                    ),
                ),
            ]);
            for (i, (k, v)) in metrics.iter().enumerate() {
                let columns = metrics.len() as i32;
                let left = i as i32 * a / columns;
                let width = (i as i32 + 1) * a / columns - left;
                draw(k, left, 289, self.small, MUTED, width);
                dc.baseline_text(
                    v,
                    rect(x + left, 308, x + left + width, 338),
                    self.heading,
                    TEXT,
                    325,
                );
            }
            if let Some(c) = c.filter(|c| !c.victims.is_empty()) {
                let n = kill_rows(w, h, c.victims.len());
                let narrow = w < 800;
                let cols = if narrow {
                    [31, 99, 192, 99, a * 56 / 100, a - 65]
                } else {
                    [
                        31,
                        104,
                        (a * 24 / 100).max(190),
                        a * 47 / 100,
                        a * 67 / 100,
                        a - 79,
                    ]
                };
                draw("№", 2, 348, self.small, MUTED, 26);
                let headings = [
                    text("Время", "Time"),
                    text("Фракция", "Faction"),
                    text("Имя", "Name"),
                    text("Оружие", "Weapon"),
                    text("Попадание", "Hit"),
                    text("Дистанция", "Distance"),
                ];
                for j in 0..if narrow { 3 } else { 6 } {
                    draw(
                        headings[j],
                        cols[j],
                        348,
                        self.small,
                        MUTED,
                        if narrow && j == 2 {
                            a - cols[j]
                        } else {
                            cols.get(j + 1).copied().unwrap_or(a) - cols[j]
                        },
                    );
                }
                let step = if narrow { 56 } else { 40 };
                let top = if pages > 1 { 382 } else { 373 };
                let pos = self
                    .kill_motion
                    .map_or(page as f64, scroll::Motion::position)
                    .clamp(0., (pages - 1) as f64);
                let first = pos.floor() as usize;
                let start = first.saturating_sub(1);
                let bottom = top + n as i32 * step;
                let offset = (pos * step as f64).round() as i32;
                for (j, f) in c.victims.iter().enumerate().take(first + n + 2).skip(start) {
                    let k = c.details.get(j);
                    let y = top + j as i32 * step - offset;
                    if y >= h - 3 || y + step <= 366 {
                        continue;
                    }
                    if y >= top && y < bottom {
                        fill(dc, &rect(x, y, x + a, y + 1), BORDER);
                    }
                    let number = k
                        .map(|k| k.index)
                        .filter(|i| *i > 0)
                        .unwrap_or(j as u32 + 1);
                    let number = number.to_string();
                    let faction = faction_label(f);
                    let time = k
                        .and_then(|v| v.elapsed)
                        .map(|n| precise(n.into()))
                        .unwrap_or_else(|| "—".into());
                    let distance = k
                        .and_then(|v| v.distance.as_ref())
                        .map(|n| format!("{n} {}", text("м", "m")))
                        .unwrap_or_else(|| "—".into());
                    let paint = |dx: i32, dy: i32| {
                        let draw = |v: &str, l: i32, y: i32, font, color, width| {
                            draw(v, l + dx, y + dy, font, color, width)
                        };
                        draw(
                            &number,
                            2,
                            y + if narrow { 6 } else { 10 },
                            self.small,
                            MUTED,
                            27,
                        );
                        for (b, v) in [
                            time.as_str(),
                            faction,
                            k.and_then(|v| v.name.as_deref()).unwrap_or("—"),
                            k.and_then(|v| v.weapon.as_deref()).unwrap_or("—"),
                            k.map_or("—", |v| v.hit_label()),
                            &distance,
                        ]
                        .iter()
                        .enumerate()
                        {
                            let right = if narrow && b == 2 {
                                a
                            } else {
                                cols.get(b + 1).copied().unwrap_or(a)
                            };
                            draw(
                                v,
                                cols[b],
                                y + if narrow {
                                    if b >= 3 { 29 } else { 6 }
                                } else {
                                    10
                                },
                                self.small,
                                if b == 2 { TEXT } else { MUTED },
                                right - cols[b] - 3,
                            );
                        }
                    };
                    // The blur stays at the viewport boundary as the same row slides through.
                    if y < top {
                        dc.edge_row(rect(x, y.max(366), x + a, top.min(y + step)), &paint);
                    }
                    if y < bottom && y + step > top {
                        dc.clipped(rect(x, top, x + a, bottom), || paint(0, 0));
                    }
                    if y + step > bottom {
                        dc.edge_row(rect(x, y.max(bottom), x + a, (y + step).min(h - 3)), &paint);
                    }
                }
            } else {
                draw(&empty_kill_list(r), 0, 355, self.font, MUTED, a);
            }
        }
        if actual(r).is_none() && !self.show_stats && c.is_none_or(|v| v.victims.is_empty()) {
            draw(
                text(
                    "≈ Время по логам может включать наблюдение.",
                    "≈ Log duration may include spectating.",
                ),
                0,
                h - 77,
                self.small,
                MUTED,
                a,
            );
        }
    }
}

#[cfg(test)]
mod history_hint_tests {
    use super::{HistoryHint::*, history_hint};

    #[test]
    fn only_a_confirmed_empty_unfiltered_journal_prompts_for_a_first_raid() {
        assert_eq!(history_hint(0, 0, true, false), FirstRaid);
        assert_eq!(history_hint(0, 0, true, true), Filtered);
        assert_eq!(history_hint(0, 6, true, true), Filtered);
        // Old raids outside the default period do not make a journal new.
        assert_eq!(history_hint(0, 6, true, false), Filtered);
        assert_eq!(history_hint(1, 6, true, false), None);
        for filtered in [true, false] {
            assert_eq!(history_hint(0, 0, false, filtered), None);
        }
    }
}

#[cfg(test)]
mod account_button_tests {
    use super::*;

    #[test]
    fn slide_interpolates_both_edges_and_reverses_without_jump() {
        let mid = slide(Some((0, 80)), (100, 140), 0.5);
        assert_eq!(mid, (50, 110));
        assert_eq!(slide(Some(mid), (0, 80), 0.), mid);
        assert_eq!(slide(Some(mid), (0, 80), 1.), (0, 80));
    }

    #[test]
    fn nine_kills_have_two_more_rows_in_default_window() {
        assert_eq!(kill_rows(1064, 701, 9), 7);
        assert_eq!(kill_rows(484, 701, 9), 5);
        assert!(kill_rows(1064, 880, 9) >= 9);
    }
    #[test]
    fn native_owner_draw_keeps_all_confirmation_digits_visible() {
        let (caption, icon) = account_button_presentation("F3A10BCD");
        assert_eq!(caption, "F3A10BCD");
        assert!(
            !icon,
            "the code gets the entire 94px header, without the icon"
        );
        assert_eq!(
            account_button_presentation(text("Войти", "Sign in")).1,
            true
        );
        let (caption, icon) = account_button_presentation(text("Подключаем…", "Connecting…"));
        assert!(!caption.is_empty());
        assert!(!icon);
    }
}
