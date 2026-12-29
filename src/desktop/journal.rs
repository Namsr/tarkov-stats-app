use super::*;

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
    num(r.combat.as_ref().and_then(|c| c.kills))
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
fn per_page(w: i32, h: i32) -> usize {
    ((h - 395) / if w < 800 { 56 } else { 40 }).max(1) as usize
}
impl Journal {
    pub(super) fn cutoff(&self, period: isize) -> NaiveDate {
        match period {
            1 => self.today - Days::new(89),
            2 => self.season_start,
            3 => self.today - Days::new(6),
            _ => self.today - Days::new(29),
        }
    }
    pub(super) fn role_matches(&self, r: &RaidRow) -> bool {
        self.mode == ARENA
            || self.role == 0
            || r.role.as_deref() == Some(["", "pmc", "scav"][self.role])
    }
    pub(super) fn mode_for_day(&self, day: NaiveDate) -> usize {
        if self.base_mode != 0 {
            return self.base_mode;
        }
        let mut mode = 0;
        for r in &self.raids {
            if r.arena.is_some()
                || !self.role_matches(r)
                || self.chosen.as_ref().is_some_and(|m| *m != r.map)
                || !DateTime::parse_from_rfc3339(&r.started_at)
                    .is_ok_and(|t| t.with_timezone(&Local).date_naive() == day)
            {
                continue;
            }
            let Some(i) = MODES.iter().position(|m| Some(*m) == r.mode.as_deref()) else {
                return 0;
            };
            if mode != 0 && i != mode {
                return 0;
            }
            mode = i;
        }
        mode
    }
    pub(super) fn layout_journal(&self, w: i32, h: i32) {
        let left = Self::content_left(w);
        let side = Self::sidebar(w);
        let edge = ((w - 880) / 2).max(16);
        let cal = cal_w(w);
        place(self.home, 12, 9, 142, 32);
        place(self.settings, w - 54, 7, 40, 36);
        place(self.site, w - 154, 8, 94, 34);
        place(self.update_button, w - 193, 7, 38, 36);
        place(self.switch_design, w - 313, 8, 112, 34);
        place(self.period, w - 173, 63, 157, 170);
        for i in 0..3 {
            place(self.extra[i], left + i as i32 * 82, 64, 80, 32);
        }
        let mut x = left;
        for (i, &item) in self.modes.iter().enumerate() {
            let width = if w < 540 && self.has_arena {
                [90, 38, 78, 38, 47][i]
            } else {
                [98, 45, 91, 46, 54][i]
            };
            place(item, x, 104, width, 29);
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
        if side == 0 {
            place(self.profile, 154, 9, 122, 32);
        } else {
            place(self.profile, 10, h - 40, side - 20, 30);
        }
        unsafe {
            let list = self.rowsize[2];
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
        place(self.density, w - 127, 370, 111, 28);
        place(self.history, left, 428, w - left - 16, h - 441);
        place(self.nav[0], edge, 64, 155, 32);
        for i in 0..2 {
            let x = w - edge - 79 + i as i32 * 41;
            place(self.nav[i + 1], x, 64, 38, 32);
            place(self.extra[8 + i], x, 249, 38, 29);
        }
    }
    pub(super) fn extra_visibility(&self) {
        unsafe {
            let parent = GetParent(self.history);
            let (w, h) = size(parent);
            let overview = !self.settings_open && self.detail.is_none();
            let paged = !self.expanded
                && !self.settings_open
                && self.position().is_some_and(|i| {
                    self.raids[self.entries[i]]
                        .combat
                        .as_ref()
                        .is_some_and(|c| c.victims.len() > per_page(w, h))
                });
            for (i, &hwnd) in self.extra.iter().enumerate() {
                let visible = match i {
                    0..=2 => overview && self.mode != ARENA,
                    3 | 4 | 6 => overview,
                    5 => self.settings_open,
                    7 => false,
                    _ => paged,
                };
                ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE });
                set_caption(
                    hwnd,
                    if i == 6 && w < 880 {
                        self.chosen.as_deref().map(label).unwrap_or(extra_label(i))
                    } else {
                        extra_label(i)
                    },
                );
            }
            let account_label = if self.demo {
                text("Войти", "Sign in").to_owned()
            } else {
                crate::app_auth::label()
            };
            set_caption(self.site, &account_label);
            for (i, &m) in self.modes.iter().enumerate() {
                set_caption(m, mode_name(i));
            }
            let cutoff = self.cutoff(SendMessageW(self.period, CB_GETCURSEL, 0, 0));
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
                    self.role = (id - ROLE) as usize;
                    if let Some(d) = self.selected_day {
                        self.mode = self.mode_for_day(d);
                    }
                }
                EARLIER | LATER => {
                    self.month = if id == EARLIER {
                        self.month - chrono::Months::new(1)
                    } else {
                        self.month + chrono::Months::new(1)
                    };
                    self.selected_day = None;
                    self.mode = self.base_mode;
                }
                ABOUT => {
                    show_message(
                        window,
                        text(
                            "Tarkov Stats\nNamsr · tarkovstats.ru\n\nРейды и время — локальные логи игры и экраны итогов. ≈ означает оценку по логам, включая возможное наблюдение. Имена и попадания распознаются локально и могут содержать ошибки.\n\nМиниатюры карт — Tarkov.dev / The Hideout · CC BY-NC-SA 4.0.",
                            "Tarkov Stats\nNamsr · tarkovstats.ru\n\nLocal game logs and results screens. ≈ marks log estimates that may include spectating. Names and hits are read locally and can contain errors.\n\nMap thumbnails — Tarkov.dev / The Hideout · CC BY-NC-SA 4.0.",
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
                        if let Some(d) = self.selected_day {
                            self.mode = self.mode_for_day(d);
                        }
                    }
                }
                KPREV | KNEXT => {
                    let (w, h) = size(window);
                    let pages = self
                        .position()
                        .and_then(|i| self.raids[self.entries[i]].combat.as_ref())
                        .map_or(0, |c| c.victims.len().div_ceil(per_page(w, h)));
                    self.kill_page = if id == KPREV {
                        self.kill_page.saturating_sub(1)
                    } else {
                        (self.kill_page + 1).min(pages.saturating_sub(1))
                    };
                    InvalidateRect(window, ptr::null(), 0);
                    return;
                }
                _ => return,
            }
            self.filter(window);
        }
    }
    pub(super) fn tick(&mut self, window: HWND) {
        unsafe {
            if let Some((t, _)) = self.slide {
                if t.elapsed().as_millis() >= 180 {
                    self.slide = None;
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

    pub(super) fn draw_date(&self, dc: &Canvas, r: RECT, day: NaiveDate, focus: bool) {
        fill(dc, &r, PANEL);
        let stat = self.calendar_counts.get(&day).copied().unwrap_or_default();
        let bg = if stat.raids == 0 { PANEL } else { stat.color() };
        let active = self.selected_day == Some(day);
        rounded(dc, r, bg, if active || focus { TEXT } else { bg }, 7);
        if active || focus {
            frame(
                dc,
                &rect(1, 1, r.right - 1, r.bottom - 1),
                if bg == MISSING { TEXT } else { BACKGROUND },
            );
        }
        dc.text(
            &day.day().to_string(),
            r,
            self.small,
            if stat.raids == 0 {
                0x838383
            } else if bg & 255 < 180 && (bg >> 8) & 255 < 115 {
                TEXT
            } else {
                BACKGROUND
            },
            true,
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
        if !matches!(id, ROLE..=KNEXT | SITE | SETTINGS | PREV | NEXT | ALL_DAYS) {
            return false;
        }
        let active = (id == ROLE + self.role as u16 && self.mode != ARENA)
            || (id == MAP_PICK && self.chosen.is_none());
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
        } else if matches!(id, ROLE..=172) && !hot {
            MUTED
        } else {
            TEXT
        };
        if id == SETTINGS && !self.settings_open {
            render::gear(dc, 20., 18., c, if hot { BORDER } else { base });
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
                SETTINGS => "←".into(),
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
                render::user_icon(dc, 17., 17., c, if hot { BORDER } else { base });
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
        if id == ROLE + self.role as u16 {
            fill(dc, &rect(0, r.bottom - 2, r.right, r.bottom), MINT);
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
        let heading = self
            .selected_day
            .map(|d| d.format("%d.%m.%Y").to_string())
            .unwrap_or_else(|| text("За период", "Period totals").into());
        draw(&heading, split + 12, 153, self.heading, TEXT, area - 101);
        let approx = if s.approx { "≈ " } else { "" };
        let kills = if s.known_kills == 0 {
            "—".into()
        } else {
            format!(
                "{}{}",
                if s.known_kills < s.raids { "≥ " } else { "" },
                s.kills
            )
        };
        let kd = if s.counts[1] > 0 && s.known_kills == s.raids && s.wins + s.losses == s.raids {
            format!("{:.2}", s.kills as f32 / s.counts[1] as f32)
        } else {
            "—".into()
        };
        let total = if s.timed == 0 {
            "—".into()
        } else {
            format!("{approx}{}", precise(s.seconds))
        };
        let avg = if s.timed == 0 {
            "—".into()
        } else {
            format!("{approx}{}", precise(s.seconds / s.timed as i64))
        };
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
            ("K/D", kd),
            (text("В среднем", "Average"), avg),
        ];
        let visible = if arena {
            &[0, 1, 2, 5][..]
        } else {
            &[0, 1, 2, 3, 4, 5][..]
        };
        for (i, &index) in visible.iter().enumerate() {
            let (k, v) = &metrics[index];
            let cols = if compact || arena { 2 } else { 3 };
            let step = (area - 16) / cols;
            let x = split + 12 + (i as i32 % cols) * step;
            let y = if compact {
                184 + i as i32 / cols * 54
            } else {
                192 + i as i32 / cols * 77
            };
            draw(k, x, y, self.small, MUTED, step);
            draw(
                v,
                x,
                y + 20,
                if step < 143 || v.len() > 7 {
                    self.heading
                } else {
                    self.bold
                },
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
                step,
            );
        }
        draw(text("История", "History"), l, 373, self.heading, TEXT, 105);
        if self.mode != ARENA && self.selected_day.is_none() && right - l > 570 {
            let quick = |s: Stats| {
                format!(
                    "{} · {} · K/D {}",
                    s.raids,
                    self.metric(s),
                    if s.counts[1] > 0 && s.known_kills == s.raids && s.wins + s.losses == s.raids {
                        format!("{:.2}", s.kills as f32 / s.counts[1] as f32)
                    } else {
                        "—".into()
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
        if self.entries.is_empty() {
            dc.text(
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
            );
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
    ) {
        let focused = unsafe {
            GetFocus() == self.history
                && SendMessageW(self.history, LVM_GETITEMSTATE, idx, LVIS_FOCUSED as isize) != 0
        };
        let hover = scroll::hovered(self.history, idx);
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
            .format(if self.selected_day.is_some() {
                "%H:%M"
            } else {
                "%d.%m  %H:%M"
            })
            .to_string();
        let top = if narrow { y - 22 } else { y - 9 };
        draw(&time, xs[0], top, MUTED, xs[1] - xs[0]);
        let mut x = xs[1];
        if !narrow
            && self.style > 0
            && let Some(i) = TILE_MAPS.iter().position(|m| *m == r.map)
        {
            dc.map(i, x, y - 12, 32);
            x += 39;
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
            draw("›", w - 14, result_y, MUTED, 13);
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
        draw("›", w - 14, result_y, MUTED, 13);
    }

    pub(super) fn paint_details(&self, dc: &Canvas, w: i32, h: i32, i: usize) {
        let r = &self.raids[self.entries[i]];
        let dx = self.slide.map_or(0, |(t, dir)| {
            ((1. - t.elapsed().as_secs_f32() / 0.18).max(0.).powi(3) * 90.) as i32 * dir
        });
        let edge = ((w - 880) / 2).max(16);
        let x = edge + dx;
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
        let role = match r.combat.as_ref().and_then(|c| c.pmc_level) {
            Some(n) if r.role.as_deref() == Some("pmc") => {
                format!("{} · {} {n}", role_label(r), text("Ур.", "Lv."))
            }
            _ => role_label(r).to_string(),
        };
        draw(label(&r.map), 0, 112, self.bold, TEXT, a - 177);
        draw(
            result_label(r),
            a - 170,
            121,
            self.heading,
            outcome_index(r).map_or(MUTED, |n| INK[n]),
            170,
        );
        let sep = if a < 580 { " · " } else { "     ·     " };
        draw(
            &format!(
                "{start}{sep}{}{sep}{role}{sep}{}",
                mode_label(r),
                duration_label(r)
            ),
            0,
            155,
            self.font,
            MUTED,
            a,
        );
        let c = r.combat.as_ref();
        let fatal = if r.outcome.as_deref() == Some("killed") {
            c.and_then(|c| c.fatal_hit.as_deref())
        } else {
            None
        };
        if fatal.is_some() {
            draw(
                &format!(
                    "{}   {}",
                    text("Смертельное попадание", "Fatal hit"),
                    crate::combat::body_label(fatal)
                ),
                0,
                181,
                self.font,
                RED,
                a,
            );
        }
        if let Some(c) = c {
            draw(
                &format!(
                    "XP  {}{sep}{}  {}{sep}{}  {}{sep}{}  {}",
                    num(c.xp),
                    text("Урон", "Damage"),
                    num(c.damage),
                    text("Выстрелы", "Shots"),
                    num(c.shots),
                    text("Попадания", "Hits"),
                    num(c.hits)
                ),
                0,
                209,
                self.small,
                TEXT,
                a,
            );
        }
        fill(dc, &rect(x, 236, x + a, 237), BORDER);
        draw(
            &format!("{}   {}", text("Убийства", "Kills"), kill_count(r)),
            0,
            251,
            self.heading,
            TEXT,
            a - 185,
        );
        if self.expanded {
            draw(
                &format!(
                    "{}   {}    ·    {}   {}",
                    text("Подготовка", "Preparation"),
                    r.preparation.map(precise).unwrap_or_else(|| "—".into()),
                    text("Перезаходы", "Reconnects"),
                    r.reconnects
                ),
                0,
                299,
                self.font,
                TEXT,
                a,
            );
            if let Some((ms, sent, received)) = r.network {
                draw(
                    &format!("RTT  {ms:.0} ms     ↑ {sent}     ↓ {received}"),
                    0,
                    326,
                    self.font,
                    TEXT,
                    a,
                );
            }
            if let Some(c) = c {
                for (j, line) in c.lines().iter().enumerate() {
                    draw(line, 0, 370 + j as i32 * 22, self.small, MUTED, a);
                }
            }
        } else if let Some(c) = c.filter(|c| !c.victims.is_empty()) {
            let n = per_page(w, h);
            let pages = c.victims.len().div_ceil(n);
            let page = self.kill_page.min(pages - 1);
            if pages > 1 {
                draw(
                    &format!("{} / {}", page + 1, pages),
                    a - 145,
                    254,
                    self.small,
                    MUTED,
                    60,
                );
            }
            let narrow = w < 800;
            let cols = if narrow {
                [4, 75, 170, 75, a * 54 / 100, a - 65]
            } else {
                [6, 83, a * 23 / 100, a * 47 / 100, a * 67 / 100, a - 79]
            };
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
                    288,
                    self.small,
                    MUTED,
                    cols.get(j + 1).copied().unwrap_or(a) - cols[j],
                );
            }
            for (j, f) in c.victims.iter().enumerate().skip(page * n).take(n) {
                let k = c.details.get(j);
                let y = 313 + (j % n) as i32 * if narrow { 56 } else { 40 };
                fill(dc, &rect(x, y, x + a, y + 1), BORDER);
                let faction = match f.as_str() {
                    "SCAV" => text("Дикий", "Scav"),
                    "PMC" => text("ЧВК", "PMC"),
                    "UNKNOWN" => "—",
                    v => v,
                };
                let time = k
                    .and_then(|v| v.elapsed)
                    .map(|n| precise(n.into()))
                    .unwrap_or_else(|| "—".into());
                let distance = k
                    .and_then(|v| v.distance.as_ref())
                    .map(|n| format!("{n} {}", text("м", "m")))
                    .unwrap_or_else(|| "—".into());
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
            }
        } else {
            draw(
                if c.and_then(|v| v.kills) == Some(0) {
                    text("Нет убийств", "No kills")
                } else {
                    text("Нет данных из списка убийств", "Kill list unavailable")
                },
                0,
                300,
                self.font,
                MUTED,
                a,
            );
        }
        if actual(r).is_none() {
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
mod account_button_tests {
    use super::*;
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
