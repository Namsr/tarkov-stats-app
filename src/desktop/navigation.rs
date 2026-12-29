use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct View {
    raid: Option<String>,
    stats: bool,
    settings: bool,
    page: usize,
    role: usize,
    base_mode: usize,
    mode: usize,
    map: Option<String>,
    month: NaiveDate,
    day: Option<NaiveDate>,
    period: usize,
    regular_period: usize,
}

#[derive(Default)]
pub(super) struct Navigation {
    past: Vec<View>,
    future: Vec<View>,
    pub period: usize,
}

impl Navigation {
    fn visit(&mut self, before: View, after: View, returning: bool) {
        if before == after {
            return;
        }
        if returning && let Some(i) = self.past.iter().rposition(|v| v == &after) {
            self.future.push(before);
            self.future.extend(self.past.drain(i + 1..).rev());
            self.past.pop();
            return;
        }
        self.future.clear();
        if self.past.len() >= 100 {
            self.past.remove(0);
        }
        self.past.push(before);
    }
    fn step(&mut self, current: View, forward: bool) -> Option<View> {
        let (from, to) = if forward {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let next = from.pop()?;
        to.push(current);
        Some(next)
    }
}

impl Journal {
    fn view(&self) -> View {
        View {
            raid: self.detail.clone(),
            stats: self.detail.is_some() && self.show_stats,
            settings: self.settings_open,
            page: if self.detail.is_some() {
                self.kill_page
            } else {
                0
            },
            role: self.role,
            base_mode: self.base_mode,
            mode: self.mode,
            map: self.chosen.clone(),
            month: self.month,
            day: self.selected_day,
            period: self.navigation.period,
            regular_period: self.regular_period,
        }
    }
    pub(super) fn track_change<T>(
        &mut self,
        returning: bool,
        action: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = self.view();
        let value = action(self);
        self.navigation.visit(before, self.view(), returning);
        value
    }
    pub(super) fn navigate(&mut self, window: HWND, forward: bool) {
        let Some(v) = self.navigation.step(self.view(), forward) else {
            return;
        };
        if !self.demo && (self.role, self.base_mode) != (v.role, v.base_mode) {
            crate::windows::save_journal_filters(v.role, v.base_mode);
        }
        if self.navigation.period != v.period {
            set_period(self.period, v.period);
        }
        let leaving = self.position();
        self.role = v.role;
        self.base_mode = v.base_mode;
        self.mode = v.mode;
        self.regular_period = v.regular_period;
        self.month = v.month;
        self.selected_day = v.day;
        self.chosen = v.map;
        self.detail = v.raid;
        self.settings_open = v.settings;
        self.show_stats = v.stats;
        self.kill_page = v.page;
        self.slide = None;
        self.filter(window);
        let (w, h) = size(window);
        self.kill_page = self
            .kill_page
            .min(self.detail_pages(w, h).saturating_sub(1));
        unsafe {
            let target = if self.settings_open {
                self.setting_buttons[0]
            } else if let Some(i) = self.position() {
                for (button, ok) in [
                    (self.nav[1], i > 0),
                    (self.nav[2], i + 1 < self.entries.len()),
                ] {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                        button,
                        i32::from(ok),
                    );
                }
                if self.mode == ARENA {
                    self.nav[0]
                } else if self.show_stats {
                    self.stats_tab
                } else {
                    self.kills_tab
                }
            } else if self.entries.is_empty() {
                self.period
            } else {
                if let Some(i) = leaving.filter(|i| *i < self.entries.len()) {
                    SendMessageW(self.history, LVM_ENSUREVISIBLE, i, 0);
                }
                self.history
            };
            focus_control(target);
            InvalidateRect(window, ptr::null(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_replays_tabs_and_branches() {
        let mut h = Navigation::default();
        let home = View {
            raid: None,
            stats: false,
            settings: false,
            page: 0,
            role: 0,
            base_mode: 2,
            mode: 2,
            map: None,
            month: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            day: None,
            period: 2,
            regular_period: 0,
        };
        let raid = View {
            raid: Some("raid".into()),
            ..home.clone()
        };
        let stats = View {
            stats: true,
            ..raid.clone()
        };
        h.visit(home.clone(), raid.clone(), false);
        h.visit(raid.clone(), stats.clone(), false);
        h.visit(stats.clone(), home.clone(), true);
        assert_eq!(h.step(home.clone(), false), None);
        assert_eq!(h.step(home.clone(), true), Some(raid.clone()));
        assert_eq!(h.step(raid.clone(), true), Some(stats.clone()));
        assert_eq!(h.step(stats.clone(), false), Some(raid.clone()));
        h.visit(raid.clone(), raid.clone(), false);
        assert_eq!(h.step(raid.clone(), true), Some(stats.clone()));
        assert_eq!(h.step(stats, false), Some(raid.clone()));
        h.visit(raid.clone(), home.clone(), false);
        assert_eq!(h.step(home, true), None);
    }
}
