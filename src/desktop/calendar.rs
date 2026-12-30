use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, VK_SHIFT,
};

pub(super) const QUICK: u16 = 190;
pub(super) const DATE_START: u16 = 194;
pub(super) const DATE_END: u16 = 195;
pub(super) const APPLY_RANGE: u16 = 196;
pub(super) const DAY_BEGIN: u32 = WM_APP + 50;
pub(super) const DAY_MOVE: u32 = WM_APP + 51;
pub(super) const DAY_COMMIT: u32 = WM_APP + 52;
pub(super) const DAY_ABORT: u32 = WM_APP + 53;
const CHOICES: [usize; 4] = [4, 3, 0, 2];
pub(super) fn shift_down() -> bool {
    unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
}
fn title(i: usize) -> &'static str {
    [
        text("Сегодня", "Today"),
        text("7 дней", "7 days"),
        text("30 дней", "30 days"),
        text("С начала сезона", "Season"),
        text("Готово", "Apply"),
    ][i]
}
fn stamp(day: NaiveDate) -> SYSTEMTIME {
    SYSTEMTIME {
        wDay: day.day() as u16,
        wMonth: day.month() as u16,
        wYear: day.year() as u16,
        ..Default::default()
    }
}
pub(super) struct RangeControls {
    pub quick: [HWND; 4],
    pub editors: [HWND; 2],
    pub apply: HWND,
    pub editing: bool,
    pub anchor: Option<NaiveDate>,
    pub drag: Option<(NaiveDate, NaiveDate)>,
    pub animate: bool,
}
impl RangeControls {
    pub fn new(
        parent: HWND,
        instance: HINSTANCE,
        button: &impl Fn(u16, &'static str) -> HWND,
    ) -> Self {
        let quick = std::array::from_fn(|i| button(QUICK + i as u16, title(i)));
        let editors = std::array::from_fn(|i| {
            let h = child(
                parent,
                instance,
                w!("SysDateTimePick32"),
                if i == 0 {
                    text("С даты", "From")
                } else {
                    text("По дату", "To")
                },
                DATE_START + i as u16,
                DTS_SHORTDATEFORMAT,
            );
            unsafe {
                SendMessageW(h, DTM_SETFORMATW, 0, w!("dd.MM.yyyy") as LPARAM);
                SetWindowSubclass(h, Some(filter_style), 1, 0);
            }
            h
        });
        Self {
            quick,
            editors,
            apply: button(APPLY_RANGE, title(4)),
            editing: false,
            anchor: None,
            drag: None,
            animate: false,
        }
    }
}
fn ordered(a: NaiveDate, b: NaiveDate) -> (NaiveDate, NaiveDate) {
    (a.min(b), a.max(b))
}
impl Journal {
    pub(super) fn calendar_floor(&self) -> NaiveDate {
        self.season_start.min(self.today - Days::new(89)).min(
            self.raids
                .iter()
                .rev()
                .find(|r| r.arena.is_some() == (self.mode == ARENA))
                .and_then(|r| DateTime::parse_from_rfc3339(&r.started_at).ok())
                .map_or(self.today, |t| t.with_timezone(&Local).date_naive()),
        )
    }
    pub(super) fn custom_span(&self) -> Option<(NaiveDate, NaiveDate)> {
        self.selected_day
            .map(|end| ordered(self.range.anchor.unwrap_or(end), end))
    }
    pub(super) fn single_day(&self) -> Option<NaiveDate> {
        self.custom_span().and_then(|(a, b)| (a == b).then_some(a))
    }
    pub(super) fn choose_dates(&mut self, window: HWND, a: NaiveDate, b: NaiveDate) {
        self.range.editing = false;
        self.range.animate = self.selected_day != Some(b) && a == b;
        self.range.anchor = Some(a);
        self.selected_day = Some(b);
        self.mode = self.base_mode;
        self.month = b.with_day(1).unwrap();
        self.filter(window);
        self.range.animate = false;
    }
    pub(super) fn pointer_day(&mut self, window: HWND, msg: u32, index: usize) {
        let valid = self.calendar.get(index).is_some_and(|&h| unsafe {
            IsWindowVisible(h) != 0
                && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h) != 0
        });
        match msg {
            DAY_BEGIN if valid => {
                let day = self.day_at(index);
                let anchor = if shift_down() {
                    self.range.anchor.or(self.selected_day).unwrap_or(day)
                } else {
                    day
                };
                self.range.drag = Some((anchor, day));
                unsafe {
                    ShowWindow(self.extra[7], SW_HIDE);
                }
                if anchor == day {
                    return;
                }
            }
            DAY_MOVE if valid => {
                let day = self.day_at(index);
                if let Some((_, b)) = &mut self.range.drag {
                    if *b == day {
                        return;
                    }
                    *b = day;
                } else {
                    return;
                }
            }
            DAY_COMMIT => {
                if let Some((a, b)) = self.range.drag.take() {
                    let end = if valid { self.day_at(index) } else { b };
                    self.choose_dates(window, a, end);
                }
                return;
            }
            DAY_ABORT => {
                if self.range.drag.take().is_none() {
                    return;
                }
            }
            _ => return,
        }
        for &button in &self.calendar {
            unsafe {
                InvalidateRect(button, ptr::null(), 0);
            }
        }
    }
    pub(super) fn range_visibility(&self, force: bool) {
        unsafe {
            let (w, _) = size(GetParent(self.history));
            let overview = !self.settings_open && self.detail.is_none();
            let free = w - Self::content_left(w) - 16 - if w < 880 { 121 } else { 0 };
            let can_fit = free >= if self.has_arena { 676 } else { 620 };
            let mut x = w - 16 - 325 - if w < 880 { 121 } else { 0 };
            for (i, &h) in self.range.quick.iter().enumerate() {
                let width = [77, 58, 66, 121][i];
                place(h, x, 104, width, 29);
                x += width + 1;
                layout_caption(h, title(i), force);
                ShowWindow(
                    h,
                    if overview && can_fit {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            let x = w - 16 - 354;
            for (i, &h) in self
                .range
                .editors
                .iter()
                .chain([&self.range.apply])
                .enumerate()
            {
                place(h, x + i as i32 * 138, 63, if i == 2 { 78 } else { 134 }, 33);
                ShowWindow(
                    h,
                    if overview && self.range.editing {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }
            layout_caption(self.range.apply, title(4), force);
        }
    }
    pub(super) fn edit_range(&mut self) {
        let (a, b) = self
            .custom_span()
            .unwrap_or((self.cutoff(self.navigation.period as isize), self.today));
        let limits = [stamp(self.calendar_floor()), stamp(self.today)];
        self.range.editing = true;
        unsafe {
            for (h, d) in self.range.editors.into_iter().zip([a, b]) {
                SendMessageW(
                    h,
                    DTM_SETRANGE,
                    (GDTR_MIN | GDTR_MAX) as usize,
                    limits.as_ptr() as LPARAM,
                );
                SendMessageW(
                    h,
                    DTM_SETSYSTEMTIME,
                    GDT_VALID as usize,
                    &stamp(d) as *const _ as LPARAM,
                );
            }
            self.show_page();
            focus_control(self.range.editors[0]);
        }
    }
    pub(super) fn apply_range(&mut self, window: HWND) {
        let mut dates = [self.today; 2];
        for (h, d) in self.range.editors.into_iter().zip(&mut dates) {
            let mut st = SYSTEMTIME::default();
            if unsafe { SendMessageW(h, DTM_GETSYSTEMTIME, 0, &mut st as *mut _ as LPARAM) }
                != GDT_VALID as isize
            {
                return;
            }
            let Some(day) =
                NaiveDate::from_ymd_opt(st.wYear.into(), st.wMonth.into(), st.wDay.into())
            else {
                return;
            };
            *d = day;
        }
        self.choose_dates(window, dates[0], dates[1]);
        unsafe {
            focus_control(self.period);
        }
    }
    pub(super) fn draw_quick(&self, dc: &Canvas, r: RECT, id: u16, focus: bool, hot: bool) {
        let i = if id == APPLY_RANGE {
            4
        } else {
            (id - QUICK) as usize
        };
        let active =
            i == 4 || (self.selected_day.is_none() && self.navigation.period == CHOICES[i]);
        let bg = if active {
            0x374522
        } else if hot {
            BORDER
        } else {
            INPUT
        };
        fill(dc, &r, BACKGROUND);
        rounded(dc, r, bg, if focus { GREEN } else { bg }, 9);
        dc.text(
            title(i),
            r,
            self.small,
            if active { 0xc7f8a7 } else { TEXT },
            true,
        );
    }
}
pub(super) fn handle_day_pointer(hwnd: HWND, msg: u32, lp: LPARAM, index: usize) -> bool {
    unsafe {
        let parent = GetParent(hwnd);
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                SendMessageW(parent, DAY_BEGIN, index, 0);
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if GetCapture() == hwnd => {
                let mut pt = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ClientToScreen(hwnd, &mut pt);
                ScreenToClient(parent, &mut pt);
                let hit = ChildWindowFromPointEx(parent, pt, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED);
                let id = GetDlgCtrlID(hit);
                let index =
                    if (FIRST_DAY as i32..FIRST_DAY as i32 + CALENDAR_DAYS as i32).contains(&id) {
                        (id - FIRST_DAY as i32) as usize
                    } else {
                        usize::MAX
                    };
                SendMessageW(
                    parent,
                    if msg == WM_MOUSEMOVE {
                        DAY_MOVE
                    } else {
                        DAY_COMMIT
                    },
                    index,
                    0,
                );
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                SendMessageW(parent, DAY_ABORT, 0, 0);
                return false;
            }
            _ => return false,
        }
        true
    }
}
