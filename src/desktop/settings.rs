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
    const SHARE_DETAILS: i32 = 48;

    fn app_rows() -> i32 {
        4
    }

    fn app_height(row: i32) -> i32 {
        Self::app_rows() * row + Self::SHARE_DETAILS
    }

    pub(super) fn new(width: i32, height: i32) -> Self {
        let left = ((width - 760) / 2).max(16);
        let extra = ((height - 642) / 13).clamp(0, 17);
        let row = 41 + extra;
        let app = 121 + 2 * extra;
        let raids = app + Self::app_height(row) + 38 + extra;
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
        let tools = (app + SettingsLayout::app_height(row) + raids - 30) / 2;
        place(b[14], right - 270, tools, 112, 30);
        place(b[13], right - 148, tools, 148, 30);
        place(b[0], left + 10, app + 1, half - 18, row - 2);
        place(b[9], left + half + 6, app + 1, half - 16, row - 2);
        place(b[1], left + 10, app + row + 1, width - 20, row - 2);
        // The ordinary sharing checkbox has a compact, keyboard-accessible
        // privacy button and a real native static disclosure below it.
        let details = app + row * 2;
        place(
            b[16],
            left + 20,
            details + 1,
            width - 174,
            SettingsLayout::SHARE_DETAILS - 2,
        );
        place(
            b[15],
            right - 148,
            details + (SettingsLayout::SHARE_DETAILS - 30) / 2,
            128,
            30,
        );
        let updates = details + SettingsLayout::SHARE_DETAILS;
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
        let lang = app + SettingsLayout::app_height(row) - row + (row - 32) / 2;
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
        let footer = bottom + 16;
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
            bottom: _,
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
            (app + SettingsLayout::app_height(row) + raids) / 2 - 9,
            self.small,
            MUTED,
            width - 278,
        );
        for (top, count, details_h) in [
            (
                app,
                SettingsLayout::app_rows(),
                SettingsLayout::SHARE_DETAILS,
            ),
            (raids, 5, 0),
        ] {
            rounded(
                dc,
                RECT {
                    left,
                    top,
                    right,
                    bottom: top + row * count + details_h,
                },
                PANEL,
                BORDER,
                12,
            );
            for i in 1..count {
                let y = top + row * i + if i >= 2 { details_h } else { 0 };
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
            app + SettingsLayout::app_height(row) - row + (row - 19) / 2,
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
    }
}

const POLICY_BODY_ID: u16 = 143;
const VERIFY_REQUEST_ID: u16 = 144;
const CASE_INPUT: u16 = 145;
const CASE_PURPOSE: u16 = 146;
const CASE_VERIFY: u16 = 147;
const CASE_STATUS: u16 = 148;

struct PrivacyNotice {
    body: String,
    shared: Shared,
}

struct PrivacyCase {
    shared: Shared,
    pending: Option<std::sync::mpsc::Receiver<crate::sync::PrivacyVerification>>,
}

fn verification_message(result: crate::sync::PrivacyVerification) -> &'static str {
    use crate::sync::PrivacyVerification::*;
    match result {
        Verified => text(
            "Запрос подтверждён. Это не удаление данных; дождитесь ответа по частному каналу.",
            "Request verified. This is not deletion; wait for the private response.",
        ),
        InvalidCase => text(
            "Код не принят. Проверьте код и выбранный вид запроса.",
            "Code not accepted. Check the code and request type.",
        ),
        PauseFailed => text(
            "Не удалось остановить обмен. Запрос не отправлен.",
            "Could not stop sharing. Request was not sent.",
        ),
        MissingCredential => text(
            "Ключ этой установки недоступен. Обратитесь через тот же частный канал.",
            "This installation's key is unavailable. Use the same private contact.",
        ),
        NotVerified => text(
            "Сервис не подтвердил ключ. Обратитесь через частный канал.",
            "The service could not verify the key. Use the private contact.",
        ),
        Expired => text(
            "Код истёк или больше не действует. Запросите новый через частный канал.",
            "The code expired or is no longer valid. Request a new one privately.",
        ),
        Temporary => text(
            "Приём временно ограничен. Повторите вручную позднее.",
            "The service is temporarily limited. Try again manually later.",
        ),
        Unavailable => text(
            "Проверка сейчас недоступна. Обратитесь через частный канал.",
            "Verification is unavailable now. Use the private contact.",
        ),
        Failed => text(
            "Не удалось подтвердить запрос. Повторите позже или обратитесь через частный канал.",
            "Could not verify the request. Try later or use the private contact.",
        ),
    }
}

unsafe extern "system" fn case_dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            set_caption(
                hwnd,
                text("Подтверждение запроса", "Verify privacy request"),
            );
            let inst = GetModuleHandleW(ptr::null());
            let note = child(
                hwnd,
                inst,
                w!("STATIC"),
                text(
                    "Введите одноразовый код из частного канала, не секретный ключ.\r\nПри отзыве или запросе удаления обмен остановится до подтверждения.",
                    "Enter the one-time case code from the private contact, not your secret key.\r\nRevocation or a deletion request stops sharing before verification.",
                ),
                149,
                0,
            );
            let input = child(
                hwnd,
                inst,
                w!("EDIT"),
                "",
                CASE_INPUT,
                ES_AUTOHSCROLL as u32 | WS_BORDER,
            );
            let purpose = child(
                hwnd,
                inst,
                w!("COMBOBOX"),
                "",
                CASE_PURPOSE,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
            );
            let verify = child(
                hwnd,
                inst,
                w!("BUTTON"),
                text("Подтвердить", "Verify request"),
                CASE_VERIFY,
                0,
            );
            let close = child(
                hwnd,
                inst,
                w!("BUTTON"),
                text("Закрыть", "Close"),
                IDCANCEL as u16,
                0,
            );
            let status = child(hwnd, inst, w!("STATIC"), "", CASE_STATUS, 0);
            if [note, input, purpose, verify, close, status]
                .iter()
                .any(|h| h.is_null())
            {
                EndDialog(hwnd, -1);
                return 1;
            }
            for h in [note, input, purpose, verify, close, status] {
                let font = SendMessageW(
                    GetDlgItem(GetParent(hwnd), POLICY_BODY_ID as i32),
                    WM_GETFONT,
                    0,
                    0,
                );
                SendMessageW(h, WM_SETFONT, font as usize, 1);
            }
            for h in [note, status] {
                SetWindowLongW(
                    h,
                    GWL_STYLE,
                    GetWindowLongW(h, GWL_STYLE) & !(WS_TABSTOP as i32),
                );
            }
            SendMessageW(input, EM_SETLIMITTEXT, 128, 0);
            for item in [
                text("Выберите вид запроса…", "Choose request type…"),
                text("Доступ / проверка", "Access / review"),
                text("Исправление", "Correction"),
                text("Отзыв временных данных", "Revoke temporary records"),
                text(
                    "Запрос на удаление временных данных",
                    "Temporary-data deletion request",
                ),
            ] {
                SendMessageW(purpose, CB_ADDSTRING, 0, wide(item).as_ptr() as LPARAM);
            }
            // No default purpose: require the user to select what they are verifying.
            SendMessageW(purpose, CB_SETCURSEL, 0, 0);
            let (w, h) = size(hwnd);
            place(note, 14, 12, w - 28, 62);
            place(input, 14, 80, w - 28, 26);
            place(purpose, 14, 116, w - 28, 150);
            place(status, 14, 151, w - 28, h - 207);
            place(verify, 14, h - 46, 256, 34);
            place(close, w - 126, h - 46, 112, 34);
            native_focus(input);
            return 0;
        }
        if matches!(
            msg,
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
        ) {
            let dc = wp as HDC;
            SetTextColor(dc, TEXT);
            SetBkColor(dc, INPUT);
            SetDCBrushColor(dc, INPUT);
            return GetStockObject(DC_BRUSH) as isize;
        }
        let context = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<PrivacyCase>;
        if context.is_null() {
            return 0;
        }
        let Ok(mut context) = (&*context).try_borrow_mut() else {
            // Native controls may send synchronous messages while a handler is
            // changing focus or captions. Do not alias the dialog state.
            return 0;
        };
        match msg {
            WM_COMMAND
                if wp as u16 == CASE_PURPOSE && (wp >> 16) as u16 == CBN_SELCHANGE as u16 =>
            {
                let stop_sharing = matches!(
                    SendMessageW(GetDlgItem(hwnd, CASE_PURPOSE as i32), CB_GETCURSEL, 0, 0),
                    3 | 4
                );
                set_caption(
                    GetDlgItem(hwnd, CASE_VERIFY as i32),
                    if stop_sharing {
                        text("Остановить обмен и подтвердить", "Stop sharing and verify")
                    } else {
                        text("Подтвердить", "Verify request")
                    },
                );
                1
            }
            WM_COMMAND if wp as u16 == CASE_VERIFY => {
                if context.pending.is_some() {
                    return 1;
                }
                let input = GetDlgItem(hwnd, CASE_INPUT as i32);
                let mut buf = [0u16; 129];
                let n = GetWindowTextW(input, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                let case = String::from_utf16_lossy(&buf[..n]);
                let status = GetDlgItem(hwnd, CASE_STATUS as i32);
                if !crate::sync::valid_privacy_case(&case) {
                    set_caption(
                        status,
                        text(
                            "Введите 64 символа: цифры 0–9 и строчные a–f.",
                            "Enter 64 characters: digits 0–9 and lowercase a–f.",
                        ),
                    );
                    return 1;
                }
                let purpose =
                    match SendMessageW(GetDlgItem(hwnd, CASE_PURPOSE as i32), CB_GETCURSEL, 0, 0) {
                        1 => crate::sync::PrivacyPurpose::Review,
                        2 => crate::sync::PrivacyPurpose::Correction,
                        3 => crate::sync::PrivacyPurpose::Revoke,
                        4 => crate::sync::PrivacyPurpose::Erase,
                        _ => {
                            set_caption(
                                status,
                                text("Выберите вид запроса.", "Choose the request type."),
                            );
                            return 1;
                        }
                    };
                let (tx, rx) = std::sync::mpsc::channel();
                // Timer drives the local dialog only; the worker performs exactly
                // one explicit request and never touches HWND or command state.
                if SetTimer(hwnd, 1, 100, None) == 0 {
                    set_caption(
                        status,
                        verification_message(crate::sync::PrivacyVerification::Failed),
                    );
                    return 1;
                }
                let shared = context.shared.clone();
                context.pending = Some(rx);
                for id in [CASE_INPUT, CASE_PURPOSE, CASE_VERIFY, IDCANCEL as u16] {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                        GetDlgItem(hwnd, id as i32),
                        0,
                    );
                }
                set_caption(status, text("Подтверждение…", "Verifying…"));
                // On an OS spawn failure the moved sender is dropped; the
                // dialog handles Disconnected as a failed verification.
                let _ = std::thread::Builder::new()
                    .name("privacy-verify".into())
                    .spawn(move || {
                        let result = crate::sync::verify_privacy_case(&shared, &case, purpose);
                        let _ = tx.send(result);
                    });
                1
            }
            WM_TIMER if wp == 1 => {
                let result = match context.pending.as_ref().map(|r| r.try_recv()) {
                    Some(Ok(v)) => v,
                    Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                        crate::sync::PrivacyVerification::Failed
                    }
                    _ => return 1,
                };
                KillTimer(hwnd, 1);
                context.pending = None;
                set_caption(
                    GetDlgItem(hwnd, CASE_STATUS as i32),
                    verification_message(result),
                );
                let verified = result == crate::sync::PrivacyVerification::Verified;
                // Only an explicit fresh click can repeat after failure. Success
                // is final for this one dialog; no auto re-submit.
                for id in [CASE_INPUT, CASE_PURPOSE, CASE_VERIFY, IDCANCEL as u16] {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                        GetDlgItem(hwnd, id as i32),
                        i32::from(!verified || id == IDCANCEL as u16),
                    );
                }
                1
            }
            WM_COMMAND if wp as u16 == IDCANCEL as u16 => {
                if context.pending.is_none() {
                    EndDialog(hwnd, 0);
                }
                1
            }
            WM_CLOSE => {
                if context.pending.is_none() {
                    EndDialog(hwnd, 0);
                }
                1
            }
            _ => 0,
        }
    }
}

fn show_case(parent: HWND, shared: Shared) {
    let context = RefCell::new(PrivacyCase {
        shared,
        pending: None,
    });
    let mut template = [0u32; 6];
    template[0] = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32;
    template[3] = 300 << 16;
    template[4] = 166;
    unsafe {
        if DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.as_ptr().cast(),
            parent,
            Some(case_dialog),
            &context as *const _ as isize,
        ) == -1
        {
            show_message(
                parent,
                text(
                    "Не удалось открыть подтверждение.",
                    "Could not open request verification.",
                ),
                MB_ICONERROR,
            );
        }
    }
}

fn policy_text(english: bool) -> String {
    // Exact bundled, version-specific source; no website access or file lookup
    // is required to inform a user before they opt in.
    let notice = include_str!("../../PRIVACY.md");
    let (en, ru) = notice.split_once("## Русский").expect("bilingual policy");
    let part = if english {
        en.to_string()
    } else {
        format!("## Русский{ru}")
    };
    part.replace("\r\n", "\n")
        .replace("**", "")
        .replace("## ", "")
        .replace("# ", "")
        .replace('\n', "\r\n")
}

unsafe extern "system" fn privacy_dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                let inst = GetModuleHandleW(ptr::null());
                set_caption(hwnd, text("Политика приватности", "Privacy notice"));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
                let context = &*(lp as *const PrivacyNotice);
                let body = &context.body;
                let edit = child(
                    hwnd,
                    inst,
                    w!("EDIT"),
                    "",
                    POLICY_BODY_ID,
                    (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_BORDER,
                );
                let close = child(
                    hwnd,
                    inst,
                    w!("BUTTON"),
                    text("Закрыть", "Close"),
                    IDCANCEL as u16,
                    BS_DEFPUSHBUTTON as u32,
                );
                let verify = child(
                    hwnd,
                    inst,
                    w!("BUTTON"),
                    text("Подтвердить запрос…", "Verify request…"),
                    VERIFY_REQUEST_ID,
                    0,
                );
                if edit.is_null() || close.is_null() || verify.is_null() {
                    EndDialog(hwnd, -1);
                    return 1;
                }
                let font = SendMessageW(
                    GetDlgItem(GetParent(hwnd), SHARE_POLICY as i32),
                    WM_GETFONT,
                    0,
                    0,
                );
                for h in [edit, close, verify] {
                    SendMessageW(h, WM_SETFONT, font as usize, 1);
                }
                SendMessageW(edit, EM_SETLIMITTEXT, body.len().max(65536), 0);
                set_caption(edit, body);
                let (w, h) = size(hwnd);
                place(edit, 14, 14, w - 28, h - 68);
                place(close, w - 126, h - 46, 112, 34);
                place(verify, 14, h - 46, 176, 34);
                SendMessageW(edit, EM_SETSEL, 0, 0);
                native_focus(edit);
                0
            }
            WM_COMMAND if wp as u16 == VERIFY_REQUEST_ID => {
                let context = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PrivacyNotice;
                if !context.is_null() {
                    show_case(hwnd, (*context).shared.clone());
                }
                1
            }
            WM_COMMAND if wp as u16 == IDOK as u16 || wp as u16 == IDCANCEL as u16 => {
                EndDialog(hwnd, 0);
                1
            }
            WM_CLOSE => {
                EndDialog(hwnd, 0);
                1
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                SetTextColor(dc, TEXT);
                SetBkColor(dc, INPUT);
                SetDCBrushColor(dc, INPUT);
                GetStockObject(DC_BRUSH) as isize
            }
            _ => 0,
        }
    }
}

pub(super) fn show_privacy(shared: Shared, window: HWND) {
    let context = PrivacyNotice {
        body: policy_text(text("ru", "en") == "en"),
        shared,
    };
    let mut template = [0u32; 6];
    template[0] = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32;
    template[3] = 340 << 16;
    template[4] = 230;
    unsafe {
        if DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.as_ptr().cast(),
            window,
            Some(privacy_dialog),
            &context as *const _ as isize,
        ) == -1
        {
            show_message(
                window,
                text(
                    "Не удалось открыть политику приватности.",
                    "Could not open the privacy notice.",
                ),
                MB_ICONERROR,
            );
        }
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
    fn bundled_privacy_is_available_in_both_languages_before_opt_in() {
        let en = policy_text(true);
        let ru = policy_text(false);
        assert!(en.contains("Privacy notice for Tarkov Stats 0.6.2"));
        assert!(en.contains("even without a raid"));
        assert!(!en.contains("Журнал остаётся"));
        assert!(ru.contains("Политика конфиденциальности Tarkov Stats 0.6.2"));
        assert!(ru.contains("даже без рейдов"));
        assert!(!ru.contains("Your journal stays"));
    }

    #[test]
    fn settings_fit_small_windows_and_expand_with_height() {
        for height in 642..=1000 {
            let layout = SettingsLayout::new(442, height);
            assert!(layout.bottom + 50 <= height);
            assert!(layout.raids - (layout.app + SettingsLayout::app_height(layout.row)) >= 38);
        }
    }
}
