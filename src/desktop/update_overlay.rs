//! App-modal updater. Native text and progress controls expose status to assistive
//! technology. No polling, simulated percentages, game hooks or second UI thread.
use super::*;
use update::UpdatePhase;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, IsWindowEnabled, SetActiveWindow,
};

const FACE: u32 = 0x171815;
const EDGE: u32 = 0x454a41;
const SOFT: u32 = 0xa9afa6;
const TRACK: u32 = 0x323730;
const ACCENT: u32 = 0x99cc6b;
const WIDTH: i32 = 416;
const HEIGHT: i32 = 160;

unsafe extern "system" fn card_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => 0, // A verified, user-initiated handoff must not be dismissed halfway.
            WM_ERASEBKGND => 1,
            WM_CTLCOLORSTATIC => {
                let dc = wp as HDC;
                let id = GetDlgCtrlID(lp as HWND);
                SetTextColor(dc, if matches!(id, 1 | 4) { TEXT } else { SOFT });
                SetBkColor(dc, FACE);
                SetDCBrushColor(dc, FACE);
                GetStockObject(DC_BRUSH) as LRESULT
            }
            WM_PAINT | WM_PRINTCLIENT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    wp as HDC
                };
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                let brush = GetStockObject(DC_BRUSH);
                let pen = GetStockObject(DC_PEN);
                let old_brush = SelectObject(dc, brush);
                let old_pen = SelectObject(dc, pen);
                SetDCBrushColor(dc, FACE);
                SetDCPenColor(dc, EDGE);
                let radius = (GetDpiForWindow(h).max(96) as i32 * 14 + 48) / 96;
                RoundRect(dc, 0, 0, r.right, r.bottom, radius, radius);
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                if msg == WM_PAINT {
                    EndPaint(h, &ps);
                }
                0
            }
            _ => DefSubclassProc(h, msg, wp, lp),
        }
    }
}

// Preserve the native progress role, range and value; only replace its themed
// frame (which otherwise consumes almost the entire five-pixel track).
unsafe extern "system" fn bar_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT | WM_PRINTCLIENT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    wp as HDC
                };
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                let brush = GetStockObject(DC_BRUSH);
                let old_brush = SelectObject(dc, brush);
                let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
                SetDCBrushColor(dc, FACE);
                FillRect(dc, &r, brush);
                SetDCBrushColor(dc, TRACK);
                RoundRect(dc, 0, 0, r.right + 1, r.bottom + 1, r.bottom, r.bottom);
                let percent = SendMessageW(h, PBM_GETPOS, 0, 0).clamp(0, 100) as i32;
                let end = (r.right * percent + 50) / 100;
                if end > 0 {
                    SetDCBrushColor(dc, ACCENT);
                    RoundRect(dc, 0, 0, end + 1, r.bottom + 1, r.bottom.min(end), r.bottom);
                }
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                if msg == WM_PAINT {
                    EndPaint(h, &ps);
                }
                0
            }
            _ => DefSubclassProc(h, msg, wp, lp),
        }
    }
}

pub(super) struct Overlay {
    owner: HWND,
    previous_focus: HWND,
    shade: HWND,
    card: HWND,
    bar: HWND,
    labels: [HWND; 5],
    fonts: [HFONT; 3],
    dpi: u32,
    disabled_owner: bool,
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            // The owned popups are also destroyed automatically when the app exits.
            if IsWindow(self.shade) != 0 && GetWindow(self.shade, GW_OWNER) == self.owner {
                if self.disabled_owner && IsWindow(self.owner) != 0 {
                    EnableWindow(self.owner, 1);
                    if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow()
                        == self.card
                    {
                        SetActiveWindow(self.owner);
                        if IsChild(self.owner, self.previous_focus) != 0 {
                            native_focus(self.previous_focus);
                        }
                    }
                }
                DestroyWindow(self.shade); // also destroys the card and all its children
            }
            for f in self.fonts {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
impl Overlay {
    pub(super) fn open(owner: HWND, version: &str) -> Option<Self> {
        unsafe {
            let inst = GetModuleHandleW(ptr::null());
            let shade = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                ptr::null(),
                WS_POPUP | 4, /* SS_BLACKRECT */
                0,
                0,
                1,
                1,
                owner,
                ptr::null_mut(),
                inst,
                ptr::null(),
            );
            if shade.is_null() {
                return None;
            }
            let mut s = Self {
                owner,
                previous_focus: GetFocus(),
                shade,
                card: ptr::null_mut(),
                bar: ptr::null_mut(),
                labels: [ptr::null_mut(); 5],
                fonts: [ptr::null_mut(); 3],
                dpi: 0,
                disabled_owner: false,
            };
            if SetLayeredWindowAttributes(shade, 0, 158, LWA_ALPHA) == 0 {
                return None;
            }
            s.card = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                wide(text("Обновление TarkovStats", "Updating TarkovStats")).as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                shade,
                ptr::null_mut(),
                inst,
                ptr::null(),
            );
            if s.card.is_null() || SetWindowSubclass(s.card, Some(card_proc), 1, 0) == 0 {
                return None;
            }
            for (i, (value, right)) in [
                (
                    text("Обновление TarkovStats", "Updating TarkovStats"),
                    false,
                ),
                (version, true),
                ("", false),
                ("", true),
                (
                    text(
                        "После установки приложение перезапустится.",
                        "The app will restart after installation.",
                    ),
                    false,
                ),
            ]
            .iter()
            .enumerate()
            {
                s.labels[i] = CreateWindowExW(
                    0,
                    w!("STATIC"),
                    wide(value).as_ptr(),
                    WS_CHILD | WS_VISIBLE | 0x80 /* SS_NOPREFIX */ | if *right { 2 } else { 0 },
                    0,
                    0,
                    1,
                    1,
                    s.card,
                    (i + 1) as HMENU,
                    inst,
                    ptr::null(),
                );
                if s.labels[i].is_null() {
                    return None;
                }
            }
            s.bar = CreateWindowExW(
                0,
                PROGRESS_CLASSW,
                wide(text("Загрузка обновления", "Update download")).as_ptr(),
                WS_CHILD | WS_VISIBLE | PBS_SMOOTH,
                0,
                0,
                1,
                1,
                s.card,
                6 as HMENU,
                inst,
                ptr::null(),
            );
            if s.bar.is_null() || SetWindowSubclass(s.bar, Some(bar_proc), 2, 0) == 0 {
                return None;
            }
            let style = GetWindowLongW(s.bar, GWL_EXSTYLE);
            SetWindowLongW(
                s.bar,
                GWL_EXSTYLE,
                style & !(WS_EX_STATICEDGE as i32 | WS_EX_CLIENTEDGE as i32),
            );
            let style = GetWindowLongW(s.bar, GWL_STYLE);
            SetWindowLongW(s.bar, GWL_STYLE, style & !(WS_BORDER as i32));
            SetWindowPos(
                s.bar,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            SendMessageW(s.bar, PBM_SETRANGE32, 0, 100);
            SendMessageW(s.bar, PBM_SETBKCOLOR, 0, TRACK as isize);
            SendMessageW(s.bar, PBM_SETBARCOLOR, 0, ACCENT as isize);
            s.layout();
            ShowWindow(s.shade, SW_SHOWNA);
            ShowWindow(s.card, SW_SHOWNOACTIVATE);
            s.disabled_owner = IsWindowEnabled(owner) != 0;
            if s.disabled_owner {
                EnableWindow(owner, 0);
            }
            SetActiveWindow(s.card);
            Some(s)
        }
    }
    pub(super) fn layout(&mut self) {
        unsafe {
            let dpi = GetDpiForWindow(self.owner).max(96);
            let scale = |v: i32| (v * dpi as i32 + 48) / 96;
            let mut r = RECT::default();
            let mut p = POINT::default();
            if GetClientRect(self.owner, &mut r) == 0 || ClientToScreen(self.owner, &mut p) == 0 {
                return;
            }
            let w = (r.right - r.left).max(1);
            let h = (r.bottom - r.top).max(1);
            let cw = scale(WIDTH).min(w);
            let ch = scale(HEIGHT).min(h);
            let flags = SWP_NOACTIVATE | SWP_NOZORDER;
            SetWindowPos(self.shade, ptr::null_mut(), p.x, p.y, w, h, flags);
            SetWindowPos(
                self.card,
                ptr::null_mut(),
                p.x + (w - cw) / 2,
                p.y + (h - ch) / 2,
                cw,
                ch,
                flags,
            );
            if self.dpi != dpi {
                let old = self.fonts;
                self.fonts = [
                    font(scale(21), 600),
                    font(scale(13), 400),
                    font(scale(13), 600),
                ];
                for (i, id) in [0, 1, 1, 2, 1].iter().enumerate() {
                    set_font(self.labels[i], self.fonts[*id]);
                }
                for f in old {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
                self.dpi = dpi;
            }
            // Width and height are in device-independent units; no absolute desktop positions.
            let logical_w = (cw * 96 / dpi as i32).max(1);
            let usable = (logical_w - 56).max(1);
            let areas = [
                rect(28, 26, (usable - 83).max(1), 32),
                rect(logical_w - 108, 34, 80, 22),
                rect(28, 71, (usable - 62).max(1), 22),
                rect(logical_w - 86, 71, 58, 22),
                rect(28, 120, usable, 28),
                rect(28, 98, usable, 5),
            ];
            for (h, a) in self.labels.into_iter().chain([self.bar]).zip(areas) {
                SetWindowPos(
                    h,
                    ptr::null_mut(),
                    scale(a.left),
                    scale(a.top),
                    scale(a.right - a.left),
                    scale(a.bottom - a.top),
                    flags,
                );
            }
            let region = CreateRoundRectRgn(0, 0, cw + 1, ch + 1, scale(14), scale(14));
            if !region.is_null() && SetWindowRgn(self.card, region, 1) == 0 {
                DeleteObject(region);
            }
        }
    }
    pub(super) fn render(&self, phase: UpdatePhase) {
        let (stage, pct) = match phase {
            UpdatePhase::Downloading { written, total } => (
                text("Скачивание обновления", "Downloading update"),
                if total == 0 {
                    None
                } else {
                    Some((u128::from(written.min(total)) * 100 / u128::from(total)) as usize)
                },
            ),
            UpdatePhase::Verifying => (text("Проверка установщика…", "Verifying installer…"), None),
            UpdatePhase::Restarting => (text("Запуск установки…", "Starting installation…"), None),
        };
        set_caption(self.labels[2], stage);
        set_caption(
            self.labels[3],
            &pct.map_or_else(String::new, |v| format!("{v}%")),
        );
        unsafe {
            if let Some(percent) = pct {
                SendMessageW(self.bar, PBM_SETPOS, percent, 0);
                ShowWindow(self.bar, SW_SHOWNOACTIVATE);
            } else {
                ShowWindow(self.bar, SW_HIDE);
            }
            // Paint the final handoff state before the old process releases its executable.
            RedrawWindow(
                self.card,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }
    }
}
impl Journal {
    pub(super) fn refresh_update_overlay(&mut self, _window: HWND) {
        if let Some(phase) = self.updates.progress() {
            if let Some(o) = self.update_overlay.as_ref() {
                o.render(phase);
            }
        } else {
            self.update_overlay.take();
        }
    }
}
