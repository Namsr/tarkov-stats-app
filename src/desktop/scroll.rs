//! Use the native ListView for selection, keyboard navigation and accessibility.
// Cover only its reserved scrollbar gutter, keeping the columns fixed.
use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
const LEAVE: u32 = 0x02a3;
const BAR: u16 = 181;
fn track(h: HWND) {
    unsafe {
        TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: h,
            dwHoverTime: 0,
        });
    }
}
fn y(lp: LPARAM) -> i32 {
    (lp >> 16) as i16 as i32
}
fn cursor_position(list: HWND) -> Option<POINT> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 || WindowFromPoint(pt) != list {
            return None;
        }
        (ScreenToClient(list, &mut pt) != 0).then_some(pt)
    }
}
pub(super) fn hover_index(list: HWND) -> Option<usize> {
    let index = unsafe { GetWindowLongPtrW(list, GWLP_USERDATA) } - 1;
    usize::try_from(index).ok()
}
// Use the same rounded pixel offset as the animated row rectangles.
fn motion_hit(first: usize, y: i32, height: i32, point: i32, count: usize) -> Option<usize> {
    if point < 0 || point < y || height <= 0 {
        return None;
    }
    let index = first.checked_add(((point as i64 - y as i64) / height as i64) as usize)?;
    (index < count).then_some(index)
}
fn hover(list: HWND, pos: Option<POINT>) {
    unsafe {
        let index = pos.map_or(-1, |pt| {
            let mut hit = LVHITTESTINFO {
                pt,
                ..Default::default()
            };
            SendMessageW(list, LVM_HITTEST, 0, &mut hit as *mut _ as LPARAM)
        });
        let old = GetWindowLongPtrW(list, GWLP_USERDATA) - 1;
        if old == index {
            return;
        }
        SetWindowLongPtrW(list, GWLP_USERDATA, index + 1);
        for i in [old, index] {
            if i >= 0 {
                SendMessageW(list, LVM_REDRAWITEMS, i as usize, i);
            }
        }
    }
}
fn hover_cursor(list: HWND) {
    let point = cursor_position(list);
    if point.is_some() {
        track(list);
    }
    hover(list, point);
}
pub(super) fn tint(c: u32) -> u32 {
    let channel = |i: u32| ((17 * 4 + ((c >> i) & 255)) / 5) << i;
    channel(0) | channel(8) | channel(16)
}
#[derive(Clone, Copy)]
struct Thumb {
    travel: i32,
    top: i32,
    height: i32,
    last: i32,
    first: i32,
}
impl Thumb {
    fn new(height: i32, count: i32, page: i32, first: i32, min_height: i32) -> Option<Self> {
        if page <= 0 || count <= page || height <= min_height {
            return None;
        }
        let h = (height * page / count).max(min_height);
        let last = count - page;
        let travel = height - h;
        Some(Self {
            travel,
            top: (first.min(last) * travel + last / 2) / last,
            height: h,
            last,
            first,
        })
    }
    fn target(self, y: i32) -> i32 {
        (y.clamp(0, self.travel) * self.last + self.travel / 2) / self.travel
    }
}
fn thumb(list: HWND, bar: HWND) -> Option<Thumb> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(bar, &mut r);
        let get = |msg| SendMessageW(list, msg, 0, 0) as i32;
        Thumb::new(
            r.bottom,
            get(LVM_GETITEMCOUNT),
            get(LVM_GETCOUNTPERPAGE),
            get(LVM_GETTOPINDEX),
            px(42),
        )
    }
}
pub(super) fn restore_top(list: HWND, bar: HWND, top: usize) {
    if let Some(t) = thumb(list, bar) {
        go(list, t, top as i32);
    }
}
fn go(list: HWND, t: Thumb, top: i32) {
    unsafe {
        let mut r = RECT::default();
        if SendMessageW(
            list,
            LVM_GETITEMRECT,
            t.first as usize,
            &mut r as *mut _ as LPARAM,
        ) != 0
        {
            let dy = (top.clamp(0, t.last) - t.first) * (r.bottom - r.top);
            if dy != 0 {
                SendMessageW(list, LVM_SCROLL, 0, dy as LPARAM);
            }
        }
    }
}
const SCROLL_MS: u128 = 230;
const WHEEL_TIMER: usize = 0x7453;
#[derive(Clone, Copy)]
pub(super) struct Motion {
    start: std::time::Instant,
    from: f64,
    slope: f64,
    target: i32,
}
impl Motion {
    pub(super) fn finished(self) -> bool {
        self.start.elapsed().as_millis() >= SCROLL_MS
    }
    pub(super) fn toward(motion: Option<Self>, first: i32, target: i32) -> Self {
        let (from, speed) = motion.map_or((first as f64, 0.), Motion::current);
        let distance = target as f64 - from;
        let slope = if speed * distance > 0. {
            speed.signum() * speed.abs().min(2.5 * distance.abs())
        } else {
            0.
        };
        Self {
            start: std::time::Instant::now(),
            from,
            slope,
            target,
        }
    }

    // Hermite interpolation: a second notch carries the current velocity
    // without overshooting or restarting the ease-in from rest.
    fn sample(self, t: f64) -> (f64, f64) {
        let t = t.clamp(0., 1.);
        let d = self.target as f64 - self.from;
        (
            self.from + d * t * t * (3. - 2. * t) + self.slope * t * (1. - t).powi(2),
            6. * d * t * (1. - t) + self.slope * (1. - t) * (1. - 3. * t),
        )
    }
    fn current(self) -> (f64, f64) {
        self.sample(self.start.elapsed().as_secs_f64() * 1000. / SCROLL_MS as f64)
    }
    pub(super) fn position(self) -> f64 {
        self.current().0
    }
}
thread_local! {
    static MOTION: std::cell::Cell<Option<Motion>> = const { std::cell::Cell::new(None) };
    static DELTA: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static STOP_CLICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub(super) fn cancel_history(list: HWND) {
    DELTA.set(0);
    stop(list);
}
fn stop(list: HWND) {
    if MOTION.take().is_some() {
        unsafe {
            KillTimer(list, WHEEL_TIMER);
            InvalidateRect(list, ptr::null(), 0);
        }
    }
}
fn wheel_target(top: i32, last: i32, delta: i32, lines: i32) -> i32 {
    top.saturating_sub(delta.saturating_mul(lines))
        .clamp(0, last)
}
fn wheel(list: HWND, bar: HWND, t: Thumb, delta: i32) {
    let motion = MOTION.get();
    let top = motion.map_or(t.first, |m| m.target);
    if delta > 0 && top == 0 || delta < 0 && top >= t.last {
        DELTA.set(0);
        return;
    }
    let raw = DELTA.get() + delta;
    DELTA.set(raw % 120);
    if raw / 120 == 0 {
        return;
    }
    let mut lines = 3u32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            (&mut lines as *mut u32).cast(),
            0,
        );
    }
    let page = unsafe { SendMessageW(list, LVM_GETCOUNTPERPAGE, 0, 0) } as u32;
    let target = wheel_target(top, t.last, raw / 120, lines.min(page) as i32);
    if target == top {
        return;
    }
    if motion_allowed()
        && (motion.is_some() || unsafe { SetTimer(list, WHEEL_TIMER, 10, None) } != 0)
    {
        MOTION.set(Some(Motion::toward(motion, t.first, target)));
    } else {
        stop(list);
        go(list, t, target);
    }
    unsafe {
        InvalidateRect(bar, ptr::null(), 0);
    }
}
// Draw the same rows into a single buffer at fractional offsets. Native report
// views round LVM_SCROLL to whole rows, so commit the final index only once.
fn paint_motion(list: HWND, m: Motion) -> bool {
    UI.with(|ui| unsafe {
        let Ok(ui) = ui.try_borrow() else {
            return false;
        };
        let Some(j) = ui.as_ref() else {
            return false;
        };
        let mut r = RECT::default();
        GetClientRect(list, &mut r);
        let mut bounds = RECT::default();
        if SendMessageW(list, LVM_GETITEMRECT, 0, &mut bounds as *mut _ as LPARAM) == 0 {
            return false;
        }
        let h = bounds.bottom - bounds.top;
        if h <= 0 || r.bottom <= 0 {
            return false;
        }
        let pos = m.position();
        let mut idx = pos.floor() as usize;
        let mut y = -(pos.fract() * h as f64).round() as i32;
        // The native top index is not committed until the animation finishes.
        // Sample the pointer once and hit-test the actual frame, not the native list.
        let hovered = cursor_position(list)
            .filter(|p| (0..list_width_px(list)).contains(&p.x) && (0..r.bottom).contains(&p.y))
            .and_then(|p| motion_hit(idx, y, h, p.y, j.entries.len()));
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(list, &mut ps);
        if let Some(dc) = Canvas::begin(hdc, r, Layer::History) {
            fill(&dc, &logical(r), PANEL);
            let space = dip(list_width_px(list));
            while y < r.bottom {
                let Some(&ri) = j.entries.get(idx) else {
                    break;
                };
                let raid = &j.raids[ri];
                if let Ok(start) = DateTime::parse_from_rfc3339(&raid.started_at) {
                    let row = RECT {
                        left: 0,
                        right: px(space),
                        top: y,
                        bottom: y + h,
                    };
                    j.history_row(
                        &dc,
                        logical(row),
                        space,
                        raid,
                        start.with_timezone(&Local),
                        idx,
                        hovered == Some(idx),
                    );
                }
                y += h;
                idx += 1;
            }
        }
        EndPaint(list, &ps);
        true
    })
}
// Keep native selection, scroll and hit testing. Paint the dirty rows in one
// buffered pass so ListView cannot expose an erased background between them.
fn paint_list(list: HWND) -> bool {
    UI.with(|ui| unsafe {
        let Ok(ui) = ui.try_borrow() else {
            return false;
        };
        let Some(j) = ui.as_ref() else { return false };
        let mut client = RECT::default();
        GetClientRect(list, &mut client);
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(list, &mut ps);
        let history = list == j.history;
        let layer = if history {
            Layer::History
        } else {
            Layer::Locations
        };
        let painted = if let Some(dc) = Canvas::begin(hdc, client, layer) {
            fill(&dc, &logical(client), PANEL);
            let width = list_width_px(list);
            let first = SendMessageW(list, LVM_GETTOPINDEX, 0, 0) as usize;
            let hovered = hover_index(list);
            let count = if history {
                j.entries.len()
            } else {
                j.ranked_maps.len()
            };
            for index in first..count {
                let mut row = RECT::default();
                if SendMessageW(list, LVM_GETITEMRECT, index, &mut row as *mut _ as LPARAM) == 0
                    || row.top >= client.bottom
                {
                    break;
                }
                row.right = width;
                if RectVisible(hdc, &row) != 0 {
                    if history {
                        let raid = &j.raids[j.entries[index]];
                        if let Ok(start) = DateTime::parse_from_rfc3339(&raid.started_at) {
                            j.history_row(
                                &dc,
                                logical(row),
                                dip(width),
                                raid,
                                start.with_timezone(&Local),
                                index,
                                hovered == Some(index),
                            );
                        }
                    } else {
                        j.location_row(&dc, row, index, hovered == Some(index));
                    }
                }
            }
            true
        } else {
            false
        };
        EndPaint(list, &ps);
        if !painted {
            InvalidateRect(list, ptr::null(), 0);
        }
        painted
    })
}
unsafe extern "system" fn list_events(
    list: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let bar = data as HWND;
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if msg == WM_PAINT {
            // Focus and selection changes can synchronously paint inside a mutable
            // Journal borrow. Preserve the last frame until the owner is available.
            if UI.with(|ui| ui.try_borrow().is_err()) {
                defer_paint(list);
                ValidateRect(list, ptr::null());
                return 0;
            }
            if GetDlgCtrlID(list) == HISTORY as i32
                && let Some(m) = MOTION.get()
                && paint_motion(list, m)
            {
                return 0;
            }
            if paint_list(list) {
                return 0;
            }
        }
        if msg == WM_MOUSEWHEEL {
            let Some(t) = thumb(list, bar) else {
                return 0;
            };
            let delta = (wp >> 16) as i16 as i32;
            if GetDlgCtrlID(list) == HISTORY as i32 {
                if STOP_CLICK.get() {
                    return 0;
                }
                hover_cursor(list);
                wheel(list, bar, t, delta);
                return 0;
            }
            if delta > 0 && t.first == 0 || delta < 0 && t.first >= t.last {
                return 0;
            }
        }
        if GetDlgCtrlID(list) == HISTORY as i32 {
            // A click on a moving frame must never activate the native list's
            // different, not-yet-committed row. First click stops the motion;
            // subsequent clicks use the stable native coordinates.
            if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK)
                && let Some(m) = MOTION.get()
            {
                stop(list);
                DELTA.set(0);
                if let Some(t) = thumb(list, bar) {
                    go(list, t, m.position().round() as i32);
                }
                STOP_CLICK.set(true);
                SetCapture(list);
                hover_cursor(list);
                UpdateWindow(list);
                InvalidateRect(bar, ptr::null(), 0);
                return 0;
            }
            // A fresh down (outside the active-motion case) supersedes a
            // swallowed click whose release might have been lost with capture.
            if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                STOP_CLICK.set(false);
            }
            if STOP_CLICK.get() {
                if msg == WM_LBUTTONUP {
                    STOP_CLICK.set(false);
                    if GetCapture() == list {
                        ReleaseCapture();
                    }
                    hover_cursor(list);
                    return 0;
                }
                if matches!(msg, WM_CAPTURECHANGED | WM_CANCELMODE | WM_NCDESTROY)
                    || msg == WM_SHOWWINDOW && wp == 0
                {
                    STOP_CLICK.set(false);
                    if matches!(msg, WM_CANCELMODE | WM_SHOWWINDOW) && GetCapture() == list {
                        ReleaseCapture();
                    }
                }
            }
            if msg == WM_TIMER && wp == WHEEL_TIMER {
                if let Some(m) = MOTION.get() {
                    if m.finished() {
                        stop(list);
                        if let Some(t) = thumb(list, bar) {
                            go(list, t, m.target);
                        }
                        hover_cursor(list);
                        // Commit the stable frame before allowing a queued click
                        // to hit its native coordinates.
                        UpdateWindow(list);
                    } else {
                        InvalidateRect(list, ptr::null(), 0);
                    }
                    InvalidateRect(bar, ptr::null(), 0);
                }
                return 0;
            }
            if matches!(
                msg,
                WM_VSCROLL
                    | WM_KEYDOWN
                    | WM_SIZE
                    | WM_SHOWWINDOW
                    | WM_NCDESTROY
                    | LVM_SCROLL
                    | LVM_ENSUREVISIBLE
                    | WM_SETREDRAW
                    | WM_LBUTTONDOWN
            ) {
                DELTA.set(0);
                stop(list);
            }
        }
        // ListView can copy highlighted pixels while moving the viewport.
        // Repaint the full visible area from the new hit test after scrolling.
        let scrolling = matches!(
            msg,
            WM_MOUSEWHEEL | WM_VSCROLL | WM_KEYDOWN | LVM_SCROLL | LVM_ENSUREVISIBLE
        );
        let geometry_changed = matches!(msg, WM_SIZE | LVM_SETITEMCOUNT | LVM_SETIMAGELIST);
        // Commit one current hit before native processing can synchronously
        // paint. A captured mouse outside the list has no hovered row.
        if msg == WM_MOUSEMOVE {
            hover_cursor(list);
        } else if scrolling || msg == LEAVE || msg == WM_SHOWWINDOW {
            hover(list, None);
        }
        let result = DefSubclassProc(list, msg, wp, lp);
        if scrolling || geometry_changed || msg == WM_LBUTTONDOWN || msg == WM_SHOWWINDOW && wp != 0
        {
            hover_cursor(list);
            if scrolling {
                InvalidateRect(list, ptr::null(), 0);
            }
            if scrolling || msg == WM_LBUTTONDOWN {
                InvalidateRect(data as HWND, ptr::null(), 0);
            }
        }
        result
    }
}
fn draw(bar: HWND, list: HWND, hdc: HDC) {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(bar, &mut r);
        if let Some(dc) = Canvas::begin(hdc, r, Layer::Button) {
            let rect = logical(r);
            fill(&dc, &rect, PANEL);
            if let Some(t) = thumb(list, bar) {
                let active = GetWindowLongPtrW(bar, GWLP_USERDATA) != 0;
                let x = rect.right / 2;
                let top = if GetDlgCtrlID(list) == HISTORY as i32
                    && let Some(m) = MOTION.get()
                {
                    dip((m.position() * t.travel as f64 / t.last as f64).round() as i32)
                } else {
                    dip(t.top)
                };
                let bottom = top + dip(t.height);
                let c = if active { 0x4c6933 } else { 0x484b45 };
                let half = (x - 1).clamp(4, 7);
                rounded(
                    &dc,
                    RECT {
                        left: x - half,
                        right: x + half,
                        top,
                        bottom,
                    },
                    c,
                    c,
                    12,
                );
                for j in [-4, 0, 4] {
                    let y = (top + bottom) / 2 + j;
                    fill(
                        &dc,
                        &RECT {
                            left: x - 4,
                            right: x + 4,
                            top: y,
                            bottom: y + 1,
                        },
                        0xd5d8d3,
                    );
                }
            }
        }
    }
}
unsafe extern "system" fn bar_events(
    bar: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let list = data as HWND;
        let state = GetWindowLongPtrW(bar, GWLP_USERDATA);
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PRINTCLIENT => {
                draw(bar, list, wp as HDC);
                return 0;
            }
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(bar, &mut p);
                draw(bar, list, dc);
                EndPaint(bar, &p);
                return 0;
            }
            WM_MOUSEWHEEL => return SendMessageW(list, msg, wp, lp),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if let Some(t) = thumb(list, bar) {
                    native_focus(list);
                    let offset = y(lp) - t.top;
                    let grab = if (0..t.height).contains(&offset) {
                        offset
                    } else {
                        t.height / 2
                    };
                    SetWindowLongPtrW(bar, GWLP_USERDATA, (grab + 1) as isize);
                    SetCapture(bar);
                    go(list, t, t.target(y(lp) - grab));
                    InvalidateRect(bar, ptr::null(), 0);
                }
                return 0;
            }
            WM_MOUSEMOVE => {
                track(bar);
                if let Some(t) = thumb(list, bar) {
                    if GetCapture() == bar && state > 0 {
                        go(list, t, t.target(y(lp) - state as i32 + 1));
                    } else {
                        let hot = if (t.top..t.top + t.height).contains(&y(lp)) {
                            -1
                        } else {
                            0
                        };
                        if hot != state {
                            SetWindowLongPtrW(bar, GWLP_USERDATA, hot);
                            InvalidateRect(bar, ptr::null(), 0);
                        }
                    }
                }
                return 0;
            }
            WM_LBUTTONUP | WM_CANCELMODE => {
                if GetCapture() == bar {
                    ReleaseCapture();
                }
                return 0;
            }
            WM_CAPTURECHANGED | LEAVE if GetCapture() != bar => {
                SetWindowLongPtrW(bar, GWLP_USERDATA, 0);
                InvalidateRect(bar, ptr::null(), 0);
            }
            _ => {}
        }
        DefSubclassProc(bar, msg, wp, lp)
    }
}
pub(super) fn attach(parent: HWND, instance: HINSTANCE, lists: [HWND; 2]) -> [HWND; 2] {
    std::array::from_fn(|i| unsafe {
        let list = lists[i];
        let bar = child(
            parent,
            instance,
            w!("STATIC"),
            text("Прокрутка", "Scroll"),
            BAR + i as u16,
            0x0100, // SS_NOTIFY
        );
        SetWindowLongW(
            bar,
            GWL_STYLE,
            (GetWindowLongW(bar, GWL_STYLE) as u32 & !WS_TABSTOP) as i32,
        );
        if SetWindowSubclass(bar, Some(bar_events), 1, list as usize) == 0
            || SetWindowSubclass(list, Some(list_events), 1, bar as usize) == 0
        {
            return ptr::null_mut();
        }
        bar
    })
}
pub(super) fn sync(list: HWND, bar: HWND) {
    unsafe {
        if GetWindowLongW(list, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
            ShowWindow(bar, SW_HIDE);
            return;
        }
        let mut r = RECT::default();
        GetWindowRect(list, &mut r);
        let mut origin = POINT::default();
        ClientToScreen(GetParent(list), &mut origin);
        let left = r.left + list_width_px(list);
        SetWindowPos(
            bar,
            HWND_TOP,
            left - origin.x,
            r.top - origin.y,
            r.right - left,
            r.bottom - r.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(bar, ptr::null(), 0);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animated_hover_matches_painted_pixel_boundaries() {
        assert_eq!(motion_hit(4, -12, 39, 0, 20), Some(4));
        assert_eq!(motion_hit(4, -12, 39, 26, 20), Some(4));
        assert_eq!(motion_hit(4, -12, 39, 27, 20), Some(5));
        assert_eq!(motion_hit(4, -12, 39, 66, 20), Some(6));
        assert_eq!(motion_hit(4, -12, 39, 27, 5), None);
        assert_eq!(motion_hit(4, -12, 39, -1, 20), None);
        assert_eq!(motion_hit(4, 0, 0, 0, 20), None);
    }
    #[test]
    fn scrolling_is_monotone_and_stops_at_target() {
        for (from, target, slope) in [(0., 3, 0.), (1., 6, 6.), (4., 0, -10.)] {
            let m = Motion {
                start: std::time::Instant::now(),
                from,
                target,
                slope,
            };
            assert_eq!(m.sample(0.), (from, slope));
            assert_eq!(m.sample(1.), (target as f64, 0.));
            for i in 1..100 {
                let (pos, v) = m.sample(i as f64 / 100.);
                assert!(
                    (pos - from) * (target as f64 - pos) >= 0. && v * (target as f64 - from) >= 0.
                );
            }
        }
    }
    #[test]
    fn scroll_bounds() {
        assert_eq!(wheel_target(0, 20, 1, 3), 0);
        assert_eq!(wheel_target(19, 20, -1, 3), 20);
        assert_eq!(wheel_target(12, 20, 2, 3), 6);
        assert!(Thumb::new(280, 5, 5, 0, 42).is_none());
        for first in [0, 1, 100, 261] {
            let t = Thumb::new(300, 266, 5, first, 42).unwrap();
            assert_eq!(t.target(-100), 0);
            assert_eq!(t.target(400), 261);
            assert!((t.target(t.top) - first).abs() <= 1);
        }
    }
}
