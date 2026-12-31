use super::*;

// Keep native controls and painted labels on the same row grid.
pub(super) struct SettingsLayout {
    left: i32,
    right: i32,
    app: i32,
    raids: i32,
    row: i32,
    bottom: i32,
}

impl SettingsLayout {
    fn app_rows() -> i32 {
        4
    }

    pub(super) fn new(width: i32, height: i32) -> Self {
        let left = ((width - 760) / 2).max(16);
        let extra = ((height - 642) / 13).clamp(0, 17);
        let row = 41 + extra;
        let app = 121 + 2 * extra;
        let raids = app + row * Self::app_rows() + 38 + extra;
        Self {
            left,
            right: width - left,
            app,
            raids,
            row,
            bottom: raids + 5 * row,
        }
    }

    fn sound_center(&self) -> i32 {
        self.bottom - self.row / 2
    }
}

pub(super) fn volume_edit(window: HWND, instance: HINSTANCE) -> HWND {
    // The preceding static supplies the native edit's accessible name.
    unsafe {
        CreateWindowExW(
            0,
            w!("STATIC"),
            w!(""),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            0,
            0,
            window,
            VOLUME_LABEL as HMENU,
            instance,
            ptr::null(),
        );
    }
    child(
        window,
        instance,
        w!("EDIT"),
        "",
        VOLUME,
        (ES_CENTER | ES_NUMBER) as u32,
    )
}

fn parse_volume(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok().map(|n| n.clamp(5, 100))
}

impl Journal {
    pub(super) fn reset_volume(&self) {
        set_caption(self.setting_buttons[11], &self.volume.to_string());
    }

    pub(super) fn commit_volume(&mut self, window: HWND) {
        let mut buf = [0; 16];
        let n =
            unsafe { GetWindowTextW(self.setting_buttons[11], buf.as_mut_ptr(), buf.len() as i32) };
        if let Some(v) = parse_volume(&String::from_utf16_lossy(&buf[..n as usize]))
            && v != self.volume
        {
            if self.demo || crate::windows::save_volume(v) {
                self.volume = v;
            } else {
                show_message(
                    window,
                    text("Не удалось сохранить громкость", "Could not save volume"),
                    MB_ICONERROR,
                );
            }
        }
        self.reset_volume();
    }

    pub(super) fn layout_settings(&self, layout: SettingsLayout) {
        let SettingsLayout {
            left,
            right,
            app,
            raids,
            row,
            bottom,
        } = layout;
        let width = right - left;
        let half = width / 2;
        let b = &self.setting_buttons;
        place(self.season_picker, right - 128, 69, 128, 30);
        let tools = (app + SettingsLayout::app_rows() * row + raids - 30) / 2;
        place(b[14], right - 270, tools, 112, 30);
        place(b[13], right - 148, tools, 148, 30);
        place(b[0], left + 10, app + 1, half - 18, row - 2);
        place(b[9], left + half + 6, app + 1, half - 16, row - 2);
        place(b[1], left + 10, app + row + 1, width - 20, row - 2);
        let updates = app + (SettingsLayout::app_rows() - 2) * row;
        place(
            self.auto_update_button,
            left + 10,
            updates + 1,
            width - 190,
            row - 2,
        );
        place(
            self.manual_update_button,
            right - 169,
            updates + (row - 30) / 2,
            159,
            30,
        );
        let lang = app + (SettingsLayout::app_rows() - 1) * row + (row - 32) / 2;
        place(b[2], right - 158, lang, 66, 32);
        place(self.english, right - 84, lang, 66, 32);
        for (i, index) in [5, 6, 7, 8].into_iter().enumerate() {
            place(
                b[index],
                left + 10,
                raids + i as i32 * row + 1,
                width - 20,
                row - 2,
            );
        }
        let sound = layout.sound_center();
        place(b[10], left + 10, bottom - row + 1, width - 182, row - 2);
        place(b[11], right - 152, sound - 10, 42, 21);
        place(b[12], right - 80, sound - 16, 62, 32);
        let footer = bottom + 43;
        place(b[3], left, footer, 183, 34);
        place(self.extra[5], (left + right - 48) / 2, footer, 48, 34);
        place(b[4], right - 182, footer, 182, 34);
    }

    pub(super) fn paint_settings(&self, dc: &Canvas, layout: SettingsLayout) {
        let SettingsLayout {
            left,
            right,
            app,
            raids,
            row,
            bottom,
        } = layout;
        let width = right - left;
        let draw = |v: &str, x, y, f, c, w| draw_text(dc, v, x, y, f, c, w);
        draw(
            text("Настройки", "Settings"),
            left,
            62,
            self.title,
            TEXT,
            width - 242,
        );
        if width >= 600 {
            draw(
                &format!("v{}", env!("CARGO_PKG_VERSION")),
                272,
                16,
                self.small,
                MUTED,
                64,
            );
        }
        draw(
            text("Начало сезона", "Season start"),
            right - 244,
            75,
            self.small,
            MUTED,
            108,
        );
        draw(
            text("ПРИЛОЖЕНИЕ", "APPLICATION"),
            left,
            app - 21,
            self.small,
            MUTED,
            width,
        );
        draw(
            text("РЕЙДЫ И ДАННЫЕ", "RAIDS AND DATA"),
            left,
            (app + SettingsLayout::app_rows() * row + raids) / 2 - 9,
            self.small,
            MUTED,
            width - 278,
        );
        for (top, count) in [(app, SettingsLayout::app_rows()), (raids, 5)] {
            rounded(
                dc,
                RECT {
                    left,
                    top,
                    right,
                    bottom: top + row * count,
                },
                PANEL,
                BORDER,
                12,
            );
            for i in 1..count {
                let y = top + row * i;
                fill(
                    dc,
                    &RECT {
                        left: left + 20,
                        top: y,
                        right: right - 20,
                        bottom: y + 1,
                    },
                    BORDER,
                );
            }
        }
        draw(
            text("Язык интерфейса", "Interface language"),
            left + 20,
            app + (SettingsLayout::app_rows() - 1) * row + (row - 19) / 2,
            self.font,
            TEXT,
            width - 192,
        );
        let y = layout.sound_center();
        let focused = unsafe { GetFocus() == self.setting_buttons[11] };
        rounded(
            dc,
            RECT {
                left: right - 158,
                top: y - 16,
                right: right - 90,
                bottom: y + 16,
            },
            INPUT,
            if focused { GREEN } else { BORDER },
            9,
        );
        draw("%", right - 108, y - 9, self.small, MUTED, 17);
        draw(
            text(
                "Старые рейды не отправляются. Итоги хранятся бессрочно.",
                "Past raids stay local. Anonymous totals are kept indefinitely.",
            ),
            left,
            bottom + 2,
            self.small,
            MUTED,
            width,
        );
        draw(
            text(
                "ID: ежедневный учёт активности даже без рейдов.",
                "Installation ID: daily activity even without raids.",
            ),
            left,
            bottom + 15,
            self.small,
            MUTED,
            width,
        );
        draw(
            text(
                "Выключение останавливает только будущие отправки.",
                "Switch off to stop future uploads.",
            ),
            left,
            bottom + 28,
            self.small,
            MUTED,
            width,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_accepts_single_percent_steps_and_bounds() {
        for (input, expected) in [
            ("", None),
            ("bad", None),
            ("0", Some(5)),
            ("5", Some(5)),
            ("37", Some(37)),
            ("100", Some(100)),
            ("999", Some(100)),
        ] {
            assert_eq!(parse_volume(input), expected);
        }
    }

    #[test]
    fn settings_fit_small_windows_and_expand_with_height() {
        for height in 642..=1000 {
            let layout = SettingsLayout::new(442, height);
            assert!(layout.bottom + 77 <= height);
            assert!(layout.raids - (layout.app + SettingsLayout::app_rows() * layout.row) >= 38);
        }
    }
}
