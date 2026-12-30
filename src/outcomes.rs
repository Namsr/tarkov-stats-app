//! Local post-raid OCR. Only an explicit diagnostic session saves thumbnails.
mod pages;
pub(crate) use pages::reset_calibration;
pub(crate) mod sheet;
mod trace;
mod wgc;
use crate::{Shared, logs, windows};
use chrono::{DateTime, Utc};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};
use winrt::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};

// Only fixed event names, timestamps and numeric counters may reach this file.
#[derive(Debug, Default)]
struct Counters {
    screen: pages::Screen,
    size: (i32, i32),
    samples: u32,
    wgc_frames: u32,
    wgc_empty: u32,
    wgc_errors: u32,
    copied: u32,
    blank: u32,
    candidate: u32,
    badges: u32,
    timers: u32,
    queued: u32,
    dropped: u32,
    stop: &'static str,
    readers: usize,
    reads: u32,
    errors: u32,
    nonempty: u32,
    partial: u32,
}
thread_local! {
    static STATS: std::cell::RefCell<Counters> = std::cell::RefCell::default();
}
fn count(f: impl FnOnce(&mut Counters)) {
    STATS.with_borrow_mut(f);
}
fn diagnostic(event: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = PathBuf::from(base)
        .join("TarkovStatsApp")
        .join("autoscreen.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= 1024 * 1024)
        && fs::rename(&path, path.with_extension("previous.log")).is_err()
    {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{} {event}",
            chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false)
        );
    }
}

fn classify(lines: &[String]) -> Option<&'static str> {
    let words: Vec<_> = lines
        .iter()
        .map(|l| {
            l.to_lowercase()
                .replace('ё', "е")
                .split(|c: char| !c.is_alphanumeric())
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let page = words.join(" ");
    if ![
        "raid ended",
        "raid exit status",
        "early extraction",
        "время рейда",
        "raid time",
        "досрочное завершение",
        "рейд завершен",
        "рейд окончен",
        "статус выхода",
    ]
    .iter()
    .any(|key| page.contains(key))
    {
        return None;
    }
    let mut status = None;
    for line in words {
        let value = match line.as_str() {
            "survived" | "выжил" => "survived",
            "killed in action"
            | "killed in action kia"
            | "убит в бою"
            | "погиб в бою"
            | "убит"
            | "погиб" => "killed",
            "дезертир" | "left the action" | "left in action" | "deserter" => "left",
            "run through" | "пробежка" | "пробежал" => "runner",
            "missing in action" | "missing in action mia" | "пропал без вести" => {
                "missing"
            }
            _ => continue,
        };
        if status.is_some_and(|s| s != value) {
            return None;
        }
        status = Some(value);
    }
    status
}

fn engines() -> Vec<OcrEngine> {
    ["ru", "en-US"]
        .iter()
        .filter_map(|s| {
            let lang = Language::CreateLanguage(&(*s).into()).ok()?;
            OcrEngine::TryCreateFromLanguage(&lang).ok()
        })
        .collect()
}

// A single frame is sufficient only for an exact localized badge with a
// matching timer layout. The generic screen parser still needs two frames.
fn badge_result(engine: &OcrEngine, label: &Badge) -> Option<&'static str> {
    if !label.timer {
        return None;
    }
    let words = read_lines(engine, &label.data, label.width, label.height).ok()?;
    let text = words.first()?.trim().to_lowercase();
    match (label.color, text.as_str()) {
        (BadgeColor::Gray, "пробежал" | "пробежка" | "run through" | "run-through") => {
            Some("runner")
        }
        (BadgeColor::Orange, "дезертир" | "left the action" | "left in action" | "deserter") => {
            Some("left")
        }
        (BadgeColor::Red, "пропал без вести" | "missing in action") => {
            Some("missing")
        }
        (BadgeColor::Red, "убит в бою" | "погиб в бою" | "killed in action") => {
            Some("killed")
        }
        (BadgeColor::Green, "выжил" | "survived") => Some("survived"),
        _ => None,
    }
}

fn recognize(engine: &OcrEngine, frame: &Frame) -> winrt::core::Result<Option<&'static str>> {
    let mut lines = read_lines(engine, &frame.gray, frame.w, frame.h)?;
    if let Some(label) = &frame.badge {
        lines.extend(read_lines(engine, &label.data, label.width, label.height)?);
        if matches!(
            (label.color == BadgeColor::Red, classify(&lines)),
            (true, Some("survived")) | (false, Some("killed"))
        ) {
            return Ok(None);
        }
    }
    Ok(classify(&lines))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum BadgeColor {
    Green,
    Red,
    Gray,
    Orange,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum StatusIcon {
    Thumb,
    Skull,
    Runner,
    Question,
    Desertion,
}

impl StatusIcon {
    fn outcome(self) -> &'static str {
        match self {
            Self::Thumb => "survived",
            Self::Skull => "killed",
            Self::Runner => "runner",
            Self::Question => "missing",
            Self::Desertion => "left",
        }
    }
    // Binary 12x12 silhouettes sampled from the in-game status icons.
    // Score both foreground and cutouts: a solid patch must never qualify.
    fn matches_icon(
        self,
        left: usize,
        cy: usize,
        h: usize,
        background: impl Fn(usize, usize) -> bool,
    ) -> bool {
        let (size, rows): (usize, [u16; 12]) = match self {
            Self::Thumb => (
                26,
                [
                    0xfff, 0xfff, 0xf7f, 0xf7f, 0xfbf, 0xf9f, 0xc0f, 0xc0b, 0xc1b, 0xe13, 0xe37,
                    0xfff,
                ],
            ),
            Self::Skull => (
                25,
                [
                    0x1f8, 0x3fc, 0x7fe, 0xffe, 0xffe, 0xffe, 0xc46, 0x4e6, 0xffe, 0xffe, 0x7fc,
                    0xf0,
                ],
            ),
            Self::Question => (
                25,
                [
                    0x1f8, 0x31e, 0x40e, 0xcef, 0xd0f, 0xccf, 0xe4f, 0xe47, 0xe03, 0x743, 0x7e0,
                    0x1c0,
                ],
            ),
            Self::Desertion => (
                26,
                [
                    0xfff, 0xe47, 0xc87, 0xc83, 0x903, 0xd03, 0xf8f, 0xfcf, 0xfcf, 0xfef, 0xfff,
                    0xfff,
                ],
            ),
            Self::Runner => (
                18,
                [
                    0x000, 0xffe, 0xcfe, 0xffe, 0xf0e, 0xe16, 0x11e, 0xf9e, 0xf9e, 0xe5c, 0xe40,
                    0xffe,
                ],
            ),
        };
        let side = (size * h + 432) / 864;
        if side < 8 || cy < side / 2 {
            return false;
        }
        let ink: u32 = rows.iter().map(|r| r.count_ones()).sum();
        let sample = |i: usize| (2 * i + 1) * side / 24;
        // The left edge can fade in over several frames. Search only the
        // icon slot, never the translated label or player name.
        for x in left + h / 200..=left + h / 38 {
            let mut lost = 0;
            let mut extra = 0;
            for (j, &mask) in rows.iter().enumerate() {
                let y = cy - side / 2 + sample(j);
                let mut actual = 0u16;
                for i in 0..12 {
                    if !background(x + sample(i), y) {
                        actual |= 1 << i;
                    }
                }
                lost += (mask & !actual).count_ones();
                extra += (actual & !mask).count_ones();
            }
            if lost * 100 <= ink * 18 && extra * 100 <= (144 - ink) * 32 {
                return true;
            }
        }
        false
    }
}

struct Badge {
    width: i32,
    height: i32,
    data: Vec<u8>,
    color: BadgeColor,
    icon: Option<StatusIcon>,
    timer: bool,
}

fn read_lines(engine: &OcrEngine, gray: &[u8], w: i32, h: i32) -> winrt::core::Result<Vec<String>> {
    let result = read_lines_inner(engine, gray, w, h);
    count(|d| {
        d.reads += 1;
        d.errors += u32::from(result.is_err());
        d.nonempty += u32::from(result.as_ref().is_ok_and(|l| !l.is_empty()));
    });
    result
}
fn read_lines_inner(
    engine: &OcrEngine,
    gray: &[u8],
    w: i32,
    h: i32,
) -> winrt::core::Result<Vec<String>> {
    let buffer = CryptographicBuffer::CreateFromByteArray(gray)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Gray8, w, h)?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(line.Text()?.to_string());
    }
    Ok(lines)
}

struct Frame {
    w: i32,
    h: i32,
    gray: Vec<u8>,
    badge: Option<Badge>,
}

// Find the continuous bright top/bottom edges of a result badge, ignoring
// the icon at its left. Scale the label for small or compressed game frames.
fn status_label(pixels: &[u8], w: usize, h: usize, color: BadgeColor, band: bool) -> Option<Badge> {
    let red = color == BadgeColor::Red;
    let neutral = color == BadgeColor::Gray;
    let background = |x: usize, y: usize| {
        let p = &pixels[(y * w + x) * 4..];
        if neutral {
            let lo = p[0].min(p[1]).min(p[2]);
            return lo > 155 && p[0].max(p[1]).max(p[2]) - lo < 22;
        }
        if color == BadgeColor::Orange {
            return p[2] > 145
                && p[1] >= 45
                && p[1].saturating_sub(p[0]) > 30
                && p[2].saturating_sub(p[1]) > 70;
        }
        if red {
            return p[1] < 45 && p[2] > 130 && p[2].saturating_sub(p[1].max(p[0])) > 100;
        }
        p[1] > 145 && p[1].saturating_sub(p[2]) > 30 && p[1].saturating_sub(p[0]) > 90
    };
    let mut left = w;
    let mut right = 0;
    let mut top = h;
    let mut bottom = 0;
    let (ys, xs) = if band {
        (0..pixels.len() / (4 * w), 0..w * 32 / 62)
    } else {
        (h * 65 / 100..h * 91 / 100, w / 4..w * 57 / 100)
    };
    for y in ys {
        let mut start = xs.start;
        for x in xs.clone() {
            if !background(x, y) {
                start = x + 1;
                continue;
            }
            if x + 1 - start >= h / 6 {
                left = left.min(start);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = y + 1;
            }
        }
    }
    let height = bottom.checked_sub(top)?;
    let width = right.checked_sub(left)?;
    if height < h / 32 || height > h / 10 || width < height * 3 || width > height * 6 {
        return None;
    }
    let scale = if red {
        (150 / height).clamp(2, 5)
    } else {
        (100 / height).clamp(2, 4)
    };
    let x0 = left + width / 4;
    let label_width = (right - x0) * scale + 16;
    let label_height = if red {
        height * scale * 2 + 32
    } else {
        height * scale + 16
    };
    let mut data = vec![255; label_width * label_height];
    for y in top + height / 7..bottom - height / 7 {
        for x in x0..right - width / 20 {
            let g = pixels[4 * (y * w + x)
                + if red || color == BadgeColor::Orange {
                    2
                } else {
                    1
                }];
            let v = g
                .saturating_sub(if red { 95 } else { 105 })
                .saturating_mul(3);
            for j in 0..scale {
                let i = (8 + (y - top) * scale + j) * label_width + 8 + (x - x0) * scale;
                data[i..i + scale].fill(v);
            }
        }
    }
    if red {
        for y in top..top + height * 4 / 10 {
            for x in right + width / 7..(right + width * 7 / 10).min(w) {
                let g = pixels[4 * (y * w + x) + 1];
                let v = 255 - g.saturating_sub(35).saturating_mul(2);
                for j in 0..scale {
                    let i = (24 + height * scale + (y - top) * scale + j) * label_width
                        + 8
                        + (x - right) * scale;
                    data[i..i + scale].fill(v);
                }
            }
        }
    }
    // Clock and digits are light against the darker area right of the badge.
    let has_ink = |from: usize, to: usize| {
        if to > w {
            return false;
        }
        let mut count = 0;
        for y in top + height * 4 / 10..bottom - height / 10 {
            for x in from..to {
                let p = &pixels[(y * w + x) * 4..];
                if p[0].min(p[1]).min(p[2]) > 115 {
                    count += 1;
                }
            }
        }
        let area = (to - from) * height / 2;
        count > area / 20 && count < area * 9 / 10
    };
    let timer = has_ink(right + width / 12, right + width / 6)
        && has_ink(right + width / 4, right + width * 2 / 3);
    Some(Badge {
        width: label_width as i32,
        height: label_height as i32,
        data,
        color,
        icon: if timer {
            let matches =
                |icon: StatusIcon| icon.matches_icon(left, (top + bottom) / 2, h, &background);
            match color {
                BadgeColor::Orange => {
                    matches(StatusIcon::Desertion).then_some(StatusIcon::Desertion)
                }
                BadgeColor::Green => matches(StatusIcon::Thumb).then_some(StatusIcon::Thumb),
                BadgeColor::Gray => matches(StatusIcon::Runner).then_some(StatusIcon::Runner),
                BadgeColor::Red => {
                    match (matches(StatusIcon::Skull), matches(StatusIcon::Question)) {
                        (true, false) => Some(StatusIcon::Skull),
                        (false, true) => Some(StatusIcon::Question),
                        _ => None,
                    }
                }
            }
        } else {
            None
        },
        timer,
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Activity {
    Idle,
    Capturing,
    Paused,
    Failed,
}
static ACTIVITY: std::sync::Mutex<Activity> = std::sync::Mutex::new(Activity::Idle);
pub fn activity() -> Activity {
    *ACTIVITY.lock().unwrap_or_else(|e| e.into_inner())
}
fn set_activity(state: Activity) {
    let mut slot = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    if *slot != state {
        *slot = state;
        drop(slot);
        crate::desktop::update_tray();
    }
}
fn log_window(hwnd: HWND) {
    unsafe {
        let mut r = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut window = RECT::default();
        let geometry = if hwnd.is_null() || GetClientRect(hwnd, &mut r) == 0 {
            "missing"
        } else if IsIconic(hwnd) != 0 {
            "minimized"
        } else if GetWindowRect(hwnd, &mut window) == 0
            || GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) == 0
        {
            "unknown"
        } else if window.left <= monitor.rcMonitor.left
            && window.top <= monitor.rcMonitor.top
            && window.right >= monitor.rcMonitor.right
            && window.bottom >= monitor.rcMonitor.bottom
        {
            "covers_monitor"
        } else if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != 0 {
            "framed"
        } else {
            "borderless"
        };
        diagnostic(format_args!(
            "window={geometry} client={}x{} monitors={} focus={} dpi={} background={} ocr={} combat={}",
            r.right,
            r.bottom,
            GetSystemMetrics(SM_CMONITORS),
            !hwnd.is_null() && GetForegroundWindow() == hwnd,
            if hwnd.is_null() {
                0
            } else {
                windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd)
            },
            windows::background_enabled(),
            windows::ocr_enabled(),
            windows::combat_enabled()
        ));
    }
}
fn foreground(pid: u32) -> Option<HWND> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut current = 0;
        GetWindowThreadProcessId(hwnd, &mut current);
        (current == pid && !hwnd.is_null() && IsIconic(hwnd) == 0).then_some(hwnd)
    }
}

// Only resolve a top-level window belonging to the verified game executable.
fn find_game_window(pid: u32) -> Option<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, data: isize) -> i32 {
        unsafe {
            let (pid, found) = &mut *(data as *mut (u32, HWND));
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, &mut owner);
            let mut r = RECT::default();
            if owner == *pid
                && IsWindowVisible(hwnd) != 0
                && GetWindow(hwnd, GW_OWNER).is_null()
                && GetClientRect(hwnd, &mut r) != 0
                && r.right >= 640
                && r.bottom >= 400
            {
                *found = hwnd;
                return 0;
            }
            1
        }
    }
    let mut pair = (pid, std::ptr::null_mut::<std::ffi::c_void>());
    unsafe {
        EnumWindows(Some(visit), std::ptr::addr_of_mut!(pair) as isize);
    }
    (!pair.1.is_null()).then_some(pair.1)
}
fn target(pid: u32, last: HWND) -> Option<HWND> {
    if let Some(h) = foreground(pid) {
        return Some(h);
    }
    if last.is_null() || !windows::background_enabled() {
        return None;
    }
    unsafe {
        let mut owner = 0;
        GetWindowThreadProcessId(last, &mut owner);
        (owner == pid && IsWindowVisible(last) != 0).then_some(last)
    }
}
fn capture(
    pid: u32,
    last: HWND,
    collector: Option<&mut pages::Collector>,
    detect_result: bool,
    fallback: &mut Instant,
    sheet: Option<&mut sheet::Sheet>,
    trace: Option<&mut trace::Trace>,
    start: Instant,
    source: &mut Option<wgc::Capture>,
) -> winrt::core::Result<Option<Option<Frame>>> {
    count(|d| {
        d.samples += 1;
        d.stop = "focus_lost";
    });
    let Some(hwnd) = target(pid, last) else {
        return Ok(None);
    };
    if source.as_ref().is_none_or(|s| s.window != hwnd) {
        *source = None;
        *source = Some(wgc::Capture::open(hwnd)?);
        set_activity(Activity::Capturing);
        diagnostic(format_args!("wgc=open"));
    }
    let Some(cap) = source.as_mut() else {
        return Ok(None);
    };
    let result = cap.next(|dc, rect| {
        let at = Instant::now();
        if target(pid, last) != Some(hwnd) || rect.right < 640 || rect.bottom < 400 {
            return None;
        }
        count(|d| {
            if d.wgc_frames == 0 {
                diagnostic(format_args!(
                    "first_frame size={}x{}",
                    rect.right, rect.bottom
                ));
            }
            d.size = (rect.right, rect.bottom);
            d.wgc_frames += 1;
        });
        let first_timer = STATS.with_borrow(|d| d.timers == 0);
        let frame = if detect_result {
            unsafe { probe(dc, rect, fallback) }
        } else {
            None
        };
        let badge = frame
            .as_ref()
            .and_then(|f| f.badge.as_ref())
            .is_some_and(|b| b.timer);
        let valid = || target(pid, last) == Some(hwnd);
        if badge
            && valid()
            && STATS.with_borrow(|d| {
                d.screen.role.is_none()
                    || d.screen.seconds.is_none()
                    || d.screen.xp.is_none()
                    || (d.screen.role == Some("pmc") && d.screen.pmc_level.is_none())
            })
        {
            let screen = pages::screen(dc, rect);
            count(|d| {
                d.screen.role = d.screen.role.or(screen.role);
                d.screen.seconds = d.screen.seconds.or(screen.seconds);
                d.screen.xp = d.screen.xp.or(screen.xp);
                if d.screen.role == Some("pmc") {
                    d.screen.pmc_level = d.screen.pmc_level.or(screen.pmc_level);
                }
            });
        }
        let mut signal = sheet::Signal::default();
        if let Some(sheet) = sheet
            && sheet::enabled()
            && valid()
        {
            if badge && first_timer {
                sheet.resume();
                diagnostic(format_args!(
                    "badge elapsed_ms={}",
                    at.duration_since(start).as_millis()
                ));
            }
            signal = sheet.sample(dc, rect, valid);
        }
        let ocr = collector.map_or("off", |pages| {
            pages.sample(dc, rect, badge, signal, at, valid)
        });
        if let Some(trace) = trace
            && trace::enabled()
            && valid()
        {
            trace.sample(
                dc,
                rect,
                at.duration_since(start).as_millis(),
                signal,
                foreground(pid).is_none(),
                badge,
                ocr,
                valid,
            );
        }
        frame
    })?;
    if result.is_none() {
        count(|d| d.wgc_empty += 1);
    }
    if target(pid, last) != Some(hwnd) {
        return Ok(None);
    }
    count(|d| d.stop = "sampling");
    Ok(Some(result.flatten()))
}

// Inspect a band spanning 52–73% of the client height. Copy the badge
// pixels before returning so OCR never needs the game window again.
unsafe fn probe(source: HDC, rect: RECT, fallback: &mut Instant) -> Option<Frame> {
    let band = unsafe { read_region(source, rect, true) }?;
    if band.badge.as_ref().is_some_and(|b| b.timer) {
        return Some(band);
    }
    // Secondary colors (e.g. run-through) need the page heading as well.
    if Instant::now() < *fallback {
        return None;
    }
    *fallback = Instant::now() + Duration::from_millis(750);
    unsafe { read_region(source, rect, false) }
}

#[cfg(test)]
unsafe fn read_frame(source: HDC, rect: RECT) -> Option<Frame> {
    unsafe { read_region(source, rect, false) }
}

unsafe fn read_region(source: HDC, rect: RECT, band: bool) -> Option<Frame> {
    unsafe {
        let sw = (rect.right * 4 / 5).min(rect.bottom);
        let sh = rect.bottom * 4 / 5;
        let h = sh.min(if band { 1728 } else { 1000 });
        let w = sw * h / sh;
        let full_h = h;
        let (sx, sy, sw, sh, w, h) = if band {
            (
                (rect.right - sw) / 2 + sw / 4,
                sh * 65 / 100,
                sw * 62 / 100,
                sh * 91 / 100 - sh * 65 / 100,
                w * 62 / 100,
                h * 91 / 100 - h * 65 / 100,
            )
        } else {
            ((rect.right - sw) / 2, 0, sw, sh, w, h)
        };
        let dc = CreateCompatibleDC(source);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            source,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let mut frame = None;
        if !dc.is_null() && !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            let copied = if old.is_null() {
                false
            } else if sw == w && sh == h {
                BitBlt(dc, 0, 0, w, h, source, sx, sy, SRCCOPY) != 0
            } else {
                SetStretchBltMode(dc, HALFTONE);
                StretchBlt(dc, 0, 0, w, h, source, sx, sy, sw, sh, SRCCOPY) != 0
            };
            if copied && GdiFlush() != 0 {
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
                // A thin scanline pass rejects ordinary loading/game frames.
                let candidate = !band || possible_badge(pixels, w as usize, full_h as usize);
                let mut blank = false;
                if band {
                    blank = pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .step_by(157)
                        .all(|p| p[0].max(p[1]).max(p[2]) < 8);
                    count(|d| {
                        d.copied += 1;
                        d.blank += u32::from(blank);
                        d.candidate += u32::from(candidate);
                    });
                }
                let badge = candidate
                    .then(|| {
                        [
                            BadgeColor::Green,
                            BadgeColor::Orange,
                            BadgeColor::Red,
                            BadgeColor::Gray,
                        ]
                        .into_iter()
                        .find_map(|color| {
                            status_label(pixels, w as usize, full_h as usize, color, band)
                        })
                    })
                    .flatten();
                if let Some(b) = &badge {
                    count(|d| {
                        d.badges += 1;
                        d.timers += u32::from(b.timer);
                    });
                }
                if band {
                    if !blank {
                        frame = Some(Frame {
                            w: 0,
                            h: 0,
                            gray: Vec::new(),
                            badge,
                        });
                    }
                } else {
                    let stride = w as usize * 4;
                    let top = (h / 5) as usize * stride;
                    let bottom = (h * 3 / 5) as usize * stride;
                    let mut gray = Vec::with_capacity((top + pixels.len() - bottom) / 4);
                    for strip in [&pixels[..top], &pixels[bottom..]] {
                        gray.extend(
                            strip
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|p| 255 - p[0].max(p[1]).max(p[2])),
                        );
                    }
                    frame = Some(Frame {
                        w,
                        h: gray.len() as i32 / w,
                        gray,
                        badge,
                    });
                }
            }
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        frame
    }
}

// A game instance creates a dated log directory. Cache its path per PID;
// the network log itself may not be created until the first raid.
fn recent_network(root: &Path) -> Option<PathBuf> {
    let dir = fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|d| {
            let name = d.file_name().into_string().ok()?;
            let (stamp, _) = name.strip_prefix("log_")?.rsplit_once('_')?;
            let date = chrono::NaiveDateTime::parse_from_str(stamp, "%Y.%m.%d_%H-%M-%S").ok()?;
            d.file_type().ok()?.is_dir().then_some((date, d.path()))
        })
        .max_by_key(|x| x.0)?
        .1;
    let app = fs::read_dir(&dir).ok()?.flatten().find_map(|f| {
        let name = f.file_name().into_string().ok()?;
        Some(name.strip_suffix(" application_000.log")?.to_owned())
    })?;
    Some(dir.join(format!("{app} network-connection_000.log")))
}

fn backend_path(network: &Path) -> Option<PathBuf> {
    let prefix = network
        .file_name()?
        .to_str()?
        .strip_suffix(" network-connection_000.log")?;
    Some(network.with_file_name(format!("{prefix} backend_000.log")))
}

fn local_trigger(text: &str) -> Option<DateTime<Utc>> {
    let (time, event) = text.lines().rev().find_map(logs::local_request)?;
    (event == logs::LocalEvent::End).then_some(time)
}

// A local endpoint alone also occurs in practice mode. Reuse the raid
// parser so a server session or a non-PvE match cannot open capture.
fn local_pve_session(backend: &Path, end: DateTime<Utc>) -> bool {
    let Some(prefix) = backend
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(" backend_000.log"))
    else {
        return false;
    };
    let Ok(app) = fs::read(backend.with_file_name(format!("{prefix} application_000.log"))) else {
        return false;
    };
    let Ok(data) = fs::read(backend) else {
        return false;
    };
    logs::has_local_end(
        &String::from_utf8_lossy(&app),
        &String::from_utf8_lossy(&data),
        end,
    )
}

fn latest_local_request(file: &Path) -> Option<DateTime<Utc>> {
    tail(file, true)?
        .lines()
        .rev()
        .find_map(logs::local_request)
        .map(|e| e.0)
}

fn trigger(file: &Path, local: bool) -> Option<DateTime<Utc>> {
    let text = tail(file, local)?;
    if local {
        local_trigger(&text)
    } else {
        parse_trigger(&text)
    }
}

fn tail(file: &Path, local: bool) -> Option<String> {
    if logs::old_file(file, crate::IMPORT_START.get().copied()) {
        return None;
    }
    let mut f = fs::File::open(file).ok()?;
    let size = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(size.saturating_sub(if local {
        65536
    } else {
        4096
    })))
    .ok()?;
    let mut bytes = Vec::new();
    f.take(65536).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn server_started_after(text: &str, end: DateTime<Utc>) -> bool {
    text.lines()
        .rev()
        .filter(|l| l.contains("|network-connection|Connect ("))
        .find_map(logs::timestamp)
        .is_some_and(|t| t > end)
}

fn parse_trigger(text: &str) -> Option<DateTime<Utc>> {
    let mut lines = text.lines().rev();
    let end = lines.find(|l| {
        l.contains("|network-connection|Statistics (")
            || l.contains("|network-connection|Connect (")
    })?;
    if !end.contains("|Statistics (")
        || !lines.next()?.ends_with(", reason: 0)")
        || !lines
            .take(3)
            .any(|l| l.contains("|network-connection|Disconnect ("))
    {
        return None;
    }
    logs::timestamp(end)
}

fn matching_raid(raids: &[logs::Raid], end: DateTime<Utc>) -> Option<&logs::Raid> {
    let mut candidates = raids.iter().filter(|r| {
        r.ended_at
            .or(r.estimated_end)
            .is_some_and(|t| (t - end).num_milliseconds().abs() <= 4000)
    });
    let raid = candidates.next()?;
    candidates.next().is_none().then_some(raid)
}

fn record(app: &Shared, root: &Path, end: DateTime<Utc>, status: &str) -> &'static str {
    let Ok(raids) = logs::scan(root) else {
        return "scan_failed";
    };
    let Some(raid) = matching_raid(&raids, end) else {
        return "no_unique_raid";
    };
    if !windows::ocr_enabled() {
        return "disabled";
    }
    let Ok(mut state) = app.lock() else {
        return "lock_failed";
    };
    if crate::save(&mut state.db, vec![raid.clone()]).is_err() {
        return "raid_save_failed";
    }
    let screen = STATS.with_borrow(|d| d.screen);
    if (screen.role.is_some() || screen.seconds.is_some())
        && state
            .db
            .execute(
                "INSERT OR IGNORE INTO raid_screen(id,role,seconds) VALUES(?1,?2,?3)",
                rusqlite::params![raid.id, screen.role, screen.seconds],
            )
            .is_err()
    {
        diagnostic(format_args!("screen_save_failed"));
    }
    match state.db.execute(
        "INSERT OR IGNORE INTO outcomes(id,outcome) VALUES(?1,?2)",
        [&raid.id, status],
    ) {
        Ok(0) => "already_saved",
        Ok(_) => "saved",
        Err(_) => "outcome_save_failed",
    }
}

// Require a horizontal bar of bounded width. A full-screen fade or
// loading flash must not consume the recognition budget.
fn possible_badge(pixels: &[u8], w: usize, h: usize) -> bool {
    pixels.chunks_exact(w * 4).step_by(3).any(|row| {
        let mut run = 0;
        for p in row.as_chunks::<4>().0.iter().step_by(4) {
            if p[2] > 130 || p[1] > 145 {
                run += 4;
            } else {
                if (h / 7..=h * 2 / 5).contains(&run) {
                    return true;
                }
                run = 0;
            }
        }
        false
    })
}

const INTERVAL: Duration = Duration::from_millis(50);
const WINDOW: Duration = Duration::from_secs(90);

fn consume(frames: std::sync::mpsc::Receiver<Frame>) -> Option<&'static str> {
    let first = frames.recv().ok()?;
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { winrt::Win32::System::WinRT::RoUninitialize() }
        }
    }
    let _apartment = Apartment;
    let mut engines_cache = None;
    let mut previous = None;
    for frame in std::iter::once(first).chain(frames) {
        if let Some(label) = &frame.badge
            && let Some(icon) = label.icon
        {
            return Some(icon.outcome());
        }
        let readers = engines_cache.get_or_insert_with(|| {
            let readers = engines();
            count(|d| d.readers = readers.len());
            readers
        });
        if let Some(label) = &frame.badge
            && let Some(value) = readers.iter().find_map(|r| badge_result(r, label))
        {
            return Some(value);
        }
        let result = if frame.gray.is_empty() {
            None
        } else {
            readers
                .iter()
                .find_map(|r| recognize(r, &frame).ok().flatten())
        };
        if result.is_some() && result == previous {
            return result;
        }
        if result.is_some() {
            count(|d| d.partial += 1);
        }
        previous = result;
    }
    None
}

// Bounded queue: at most one waiting frame, even when OCR takes longer
// than the polling interval. The worker drains it on focus loss or timeout.
fn watch_result(
    mut sample: impl FnMut(&mut Instant) -> Option<Option<Frame>>,
    window: Duration,
) -> Option<&'static str> {
    thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let worker = scope.spawn(move || (consume(rx), STATS.take()));
        let deadline = Instant::now() + window;
        let mut strong_attempts = 0;
        let mut fallback = Instant::now();
        while Instant::now() < deadline && !worker.is_finished() {
            let tick = Instant::now();
            let before = STATS.with_borrow(|d| d.blank);
            let Some(frame) = sample(&mut fallback) else {
                break;
            };
            if let Some(frame) = frame {
                let strong = frame.gray.is_empty();
                match tx.try_send(frame) {
                    Ok(()) => {
                        count(|d| d.queued += 1);
                        strong_attempts += usize::from(strong)
                    }
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
                    Err(std::sync::mpsc::TrySendError::Full(_)) => count(|d| d.dropped += 1),
                }
                if strong_attempts >= 10 {
                    count(|d| d.stop = "badge_limit");
                    break;
                }
            }
            let blank = STATS.with_borrow(|d| d.blank != before);
            let delay = if blank {
                Duration::from_millis(100)
            } else {
                INTERVAL
            };
            thread::sleep(
                (tick + delay)
                    .min(deadline)
                    .saturating_duration_since(Instant::now()),
            );
        }
        drop(tx);
        let timed_out = Instant::now() >= deadline;
        let Ok((result, ocr)) = worker.join() else {
            count(|d| d.stop = "worker_failed");
            return None;
        };
        count(|d| {
            d.readers = ocr.readers;
            d.reads = ocr.reads;
            d.errors = ocr.errors;
            d.nonempty = ocr.nonempty;
            d.partial = ocr.partial;
            if result.is_some() {
                d.stop = "recognized"
            } else if d.queued > 0 && d.readers == 0 {
                d.stop = "ocr_unavailable"
            } else if timed_out && matches!(d.stop, "sampling" | "paused" | "focus_lost") {
                d.stop = "timeout"
            }
        });
        result
    })
}

// A player can return to the result page after briefly switching windows.
fn remaining_window(lag_ms: i64) -> Option<Duration> {
    WINDOW
        .checked_sub(Duration::from_millis(lag_ms.try_into().ok()?))
        .filter(|d| !d.is_zero())
}

#[derive(Default)]
struct FocusGate {
    paused: bool,
    next_sample: Option<Instant>,
}
impl FocusGate {
    fn poll(
        &mut self,
        now: Instant,
        focused: bool,
        fallback: &mut Instant,
        take: impl FnOnce(&mut Instant) -> Option<Option<Frame>>,
    ) -> Option<Option<Frame>> {
        if !focused {
            self.paused = true;
            return Some(None);
        }
        if self.paused {
            *fallback = now;

            self.paused = false;
        }
        if self.next_sample.is_some_and(|t| t > now) {
            return Some(None);
        }
        let result = take(fallback);
        // Alt+Tab may occur between checking focus and copying the pixels.
        if result.is_none() {
            self.paused = true;
            self.next_sample = Some(now + Duration::from_millis(200));
            return Some(None);
        }
        result
    }
}

pub struct Watcher {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}
pub fn start(app: Shared, root: PathBuf) -> Watcher {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let signal = stop.clone();
    let worker = thread::spawn(move || {
        watch(app, root, || {
            signal.load(std::sync::atomic::Ordering::Acquire)
        })
    });
    Watcher {
        stop,
        worker: Some(worker),
    }
}
fn watch(app: Shared, root: PathBuf, stopping: impl Fn() -> bool) {
    let mut last_state = "";
    let mut state = |name: &'static str| {
        if last_state != name {
            diagnostic(format_args!("state={name}"));
            last_state = name;
        }
    };
    if let Err(e) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        set_activity(Activity::Failed);
        diagnostic(format_args!("wgc=init_error code={:?}", e.code()));
        return;
    }
    diagnostic(format_args!(
        "backend=wgc supported={}",
        winrt::Graphics::Capture::GraphicsCaptureSession::IsSupported().unwrap_or(false)
    ));
    state("started");
    if windows::save_raid_screens() {
        diagnostic(format_args!("raid_screens=enabled local_only=true"));
    }
    if sheet::enabled() {
        diagnostic(format_args!(
            "sheets=enabled interval_ms=250 retention=development max_session_hours=6"
        ));
    }
    if trace::enabled() {
        diagnostic(format_args!(
            "timings=enabled max_seconds=600 full_limit=96 scope=game_window"
        ));
    }
    let mut cached = None;
    let mut game_window = std::ptr::null_mut();
    let mut lookup_at = Instant::now();
    let mut other_pid = 0;
    let mut modified = None;
    let mut seen = None;
    let mut discovered = Instant::now();
    let mut last_close = None;
    while !stopping() {
        if !windows::capture_enabled() {
            state("disabled");
            cached = None;
            thread::park_timeout(Duration::from_secs(5));
            continue;
        }
        thread::park_timeout(if cached.is_some() {
            Duration::from_millis(200)
        } else {
            Duration::from_secs(1)
        });
        if stopping() {
            break;
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        }
        if let Some((game_pid, _)) = &cached
            && pid != *game_pid
            && windows::background_enabled()
            && target(*game_pid, game_window).is_some()
        {
            pid = *game_pid;
        } else if Instant::now() >= lookup_at
            && windows::background_enabled()
            && !matches!(&cached,Some((p,_)) if pid==*p)
        {
            lookup_at = Instant::now() + Duration::from_secs(2);
            if let Some(game) = windows::game_pid(None)
                && let Some(hwnd) = find_game_window(game)
            {
                pid = game;
                other_pid = 0;
                game_window = hwnd;
            }
        }
        if pid == 0 || pid == other_pid {
            state("waiting_for_game_focus");
            continue;
        }
        if !matches!(&cached, Some((p, _)) if pid == *p) {
            if !windows::game_process(Some(pid)) {
                state("waiting_for_game_focus");
                other_pid = pid;
                continue;
            }
            other_pid = 0;
            let Some(path) = recent_network(&root) else {
                state("no_log_directory");
                continue;
            };
            game_window = target(pid, game_window).unwrap_or_default();
            cached = Some((pid, path));
            discovered = Instant::now();
            modified = None;
        }
        if let Some(h) = foreground(pid) {
            game_window = h;
        }
        let Some((_, path)) = &cached else { continue };
        // The game can create its new directory after the first poll.
        if discovered.elapsed() > Duration::from_secs(60) {
            if !windows::game_process(Some(pid)) {
                cached = None;
                continue;
            }
            if let Some(p) = recent_network(&root)
                && p != *path
            {
                cached = Some((pid, p));
                modified = None;
                discovered = Instant::now();
                continue;
            }
            discovered = Instant::now();
        }
        let Some(backend) = backend_path(path) else {
            continue;
        };
        let version = |file: &Path| {
            fs::metadata(file)
                .ok()
                .map(|m| (m.len(), m.modified().ok()))
        };
        let versions = (version(path), version(&backend));
        if versions == (None, None) {
            state("waiting_for_logs");
            continue;
        }
        state("watching");
        if modified == Some(versions) {
            continue;
        }
        modified = Some(versions);
        let Some((end, local)) = [
            (trigger(path, false), false),
            (trigger(&backend, true), true),
        ]
        .into_iter()
        .filter_map(|(end, kind)| end.map(|e| (e, kind)))
        .max_by_key(|e| e.0) else {
            continue;
        };
        if seen.is_some_and(|last| last >= end) {
            continue;
        }
        seen = Some(end);
        let lag = (Utc::now() - end).num_milliseconds();
        let Some(remaining) = remaining_window(lag) else {
            diagnostic(format_args!("stale end={end} lag_ms={lag}"));
            continue;
        };
        if !windows::game_process(Some(pid)) {
            continue;
        }
        if local && !local_pve_session(&backend, end) {
            continue;
        }
        STATS.take();
        let start = Instant::now();
        let extended = trace::enabled();
        let remaining = if extended {
            remaining + (trace::LIMIT - WINDOW)
        } else {
            remaining
        };
        let deadline = start + remaining;
        let mut gate = FocusGate::default();
        let mut verify_at = start;
        diagnostic(format_args!(
            "trigger end={end} lag_ms={lag} remaining_ms={} local={local}",
            remaining.as_millis()
        ));
        log_window(game_window);
        let mut source = None;
        let mut retry_at = start;
        let mut sheet = sheet::enabled().then(|| sheet::Sheet::new(start));
        let mut trace = trace::Trace::start(end);
        let mut pages = windows::combat_enabled().then(|| pages::Collector::start(end, start));
        let done = pages.as_ref().map(|p| p.done.clone());
        let mut sample = |fallback: &mut Instant, detect: bool| {
            if stopping() || !windows::capture_enabled() || (extended && !trace::enabled()) {
                count(|d| d.stop = "disabled");
                return None;
            }
            let now = Instant::now();
            if let Some(h) = foreground(pid) {
                game_window = h;
            }
            let focused = target(pid, game_window).is_some();
            if done
                .as_ref()
                .is_some_and(|d| d.load(std::sync::atomic::Ordering::Acquire))
            {
                count(|d| d.stop = "last_page");
                return None;
            }
            if !detect
                && (!windows::combat_enabled()
                    || done
                        .as_ref()
                        .is_none_or(|d| d.load(std::sync::atomic::Ordering::Acquire)))
            {
                return None;
            }
            let resumed = gate.paused && focused;
            if now >= verify_at || resumed {
                verify_at = now + Duration::from_secs(1);
                // Players can switch between BSG servers and local PvE without
                // restarting the client. A start on either path ends sampling.
                let changed = latest_local_request(&backend).is_some_and(|t| t > end)
                    || if local {
                        tail(path, false).is_some_and(|text| server_started_after(&text, end))
                    } else {
                        trigger(path, false) != Some(end)
                    };
                if !windows::game_process(Some(pid)) || changed {
                    count(|d| d.stop = "session_changed");
                    return None;
                }
            }
            if now >= deadline {
                return None;
            }
            let was_paused = gate.paused;
            if resumed && let Some(s) = sheet.as_mut() {
                s.resume();
            }
            let result = gate.poll(now, focused, fallback, |fallback| {
                if now < retry_at {
                    return Some(None);
                }
                match capture(
                    pid,
                    game_window,
                    pages.as_mut(),
                    detect && windows::ocr_enabled(),
                    fallback,
                    sheet.as_mut(),
                    trace.as_mut(),
                    start,
                    &mut source,
                ) {
                    Ok(frame) => frame,
                    Err(err) => {
                        source = None;
                        retry_at = Instant::now() + Duration::from_secs(2);
                        count(|d| {
                            d.wgc_errors += 1;
                            d.stop = "wgc_error";
                        });
                        set_activity(Activity::Failed);
                        diagnostic(format_args!("wgc=error code={:?}", err.code()));
                        Some(None)
                    }
                }
            });
            if gate.paused {
                source = None;
                retry_at = now;
            }
            if gate.paused != was_paused {
                let event = if gate.paused { "pause" } else { "resume" };
                if gate.paused {
                    set_activity(Activity::Paused);
                    count(|d| d.stop = "paused");
                }
                diagnostic(format_args!(
                    "{event} end={end} elapsed_ms={}",
                    start.elapsed().as_millis()
                ));
            }
            result
        };
        let value = if windows::ocr_enabled() {
            watch_result(
                |f| sample(f, true),
                deadline.saturating_duration_since(Instant::now()),
            )
        } else {
            None
        };
        diagnostic(format_args!(
            "outcome_ready={} elapsed_ms={}",
            value.is_some(),
            start.elapsed().as_millis()
        ));
        let db = value.map_or("no_result", |v| record(&app, &root, end, v));
        if db == "saved" {
            crate::chime::notify();
        }
        if done.is_some() {
            diagnostic(format_args!("outcome_db={db} continuing_pages=true"));
            let mut next = Instant::now();
            let until = deadline;
            while Instant::now() < until && sample(&mut next, false).is_some() {
                thread::sleep(Duration::from_millis(70));
            }
        }
        drop(sample);
        drop(source);
        if Instant::now() >= deadline {
            count(|d| d.stop = "timeout");
        }
        if let Some(t) = trace {
            t.finish();
        }
        set_activity(Activity::Idle);
        last_close = Some(Instant::now());
        if let Some(p) = pages {
            p.finish(&app, &root, end, db == "no_result");
        }

        diagnostic(format_args!(
            "finish end={end} elapsed_ms={} db={db} {:?}",
            start.elapsed().as_millis(),
            STATS.take()
        ));
        if let Some(sheet) = sheet {
            sheet.finish(end);
        }
    }
    wgc::finish_apartment(last_close);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_game_focus() {
        assert_eq!(remaining_window(6410), Some(Duration::from_millis(83590)));
        assert_eq!(remaining_window(36000), Some(Duration::from_secs(54)));
        assert_eq!(remaining_window(89999), Some(Duration::from_millis(1)));
        assert_eq!(remaining_window(90000), None);
        assert_eq!(remaining_window(-1), None);
        let start = Instant::now();
        let mut gate = FocusGate::default();
        let mut fallback = start + WINDOW;
        let mut calls = 0;
        for (ms, focus) in [
            (0, true),
            (3500, false),
            (24000, false),
            (29500, true),
            (30000, false),
            (32000, true),
        ] {
            let now = start + Duration::from_millis(ms);
            assert!(
                gate.poll(now, focus, &mut fallback, |f| {
                    calls += 1;
                    if ms != 0 {
                        assert_eq!(*f, now);
                    }
                    Some(None)
                })
                .is_some()
            );
        }
        assert_eq!(calls, 3);
        assert!(gate.poll(start, true, &mut fallback, |_| None).is_some());
        assert!(gate.paused);
    }
    #[test]
    fn rejects_uncertain_results() {
        let check = |s: &str| classify(&s.lines().map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(check("Рейд окончен\nУбит в бою"), Some("killed"));
        assert_eq!(check("Рейд окончен\nПробежал"), Some("runner"));
        assert_eq!(check("Пробежал"), None);
        assert_eq!(check("Рейд окончен\nДезертир"), Some("left"));
        assert_eq!(check("RAID ENDED\nRun-Through"), Some("runner"));
        assert_eq!(check("Рейд завершён\nПропал без вести"), Some("missing"));
        assert_eq!(check("Survived"), None);
        assert_eq!(check("RAID ENDED\nEARLY EXTRACTION"), None);
        assert_eq!(check("EARLY EXTRACTION\nKilled in Action"), Some("killed"));
        assert_eq!(check("Raid ended\nkilled by someone"), None);
        assert_eq!(check("Raid ended\nSurvived\nKilled in Action"), None);
    }
    #[test]
    fn local_end_ignores_response_and_expires_at_next_start() {
        let end = "2026-12-29 01:13:41.831|1|Info|backend|---> Request HTTPS, id [85]: URL: https://example.test/v2/client/match/local/end.";
        let reply = end.replace("---> Request", "<--- Response");
        let start = end.replace("/end.", "/start.");
        assert_eq!(local_trigger(&reply), None);
        let connection =
            "2026-12-29 01:14:00.001|1|Info|network-connection|Connect (address: demo)";
        assert!(server_started_after(
            connection,
            logs::timestamp(end).unwrap()
        ));
        assert!(!server_started_after(
            connection,
            logs::timestamp(connection).unwrap()
        ));
        assert_eq!(
            local_trigger(&format!("{end}\n{reply}")),
            logs::timestamp(end)
        );
        assert_eq!(local_trigger(&format!("{end}\n{start}")), None);
    }

    #[test]
    #[ignore = "requires a directory with local PvE logs"]
    fn replay_local_pve() {
        let root = PathBuf::from(std::env::var_os("EFT_LOGS").unwrap());
        let backend = backend_path(&recent_network(&root).unwrap()).unwrap();
        let data = fs::read_to_string(&backend).unwrap();
        let raids = logs::scan(&root).unwrap();
        let mut count = 0;
        for (end, kind) in data.lines().filter_map(logs::local_request) {
            if kind != logs::LocalEvent::End || !local_pve_session(&backend, end) {
                continue;
            }
            let r = matching_raid(&raids, end).unwrap();
            assert_eq!(r.metrics.mode, Some("Pve"));
            println!("{} {} {}", r.map, r.started_at, end);
            count += 1;
        }
        assert!(count > 0);
    }

    #[test]
    fn solid_badges_without_icon_are_not_outcomes() {
        for color in [
            StatusIcon::Runner,
            StatusIcon::Thumb,
            StatusIcon::Skull,
            StatusIcon::Question,
            StatusIcon::Desertion,
        ] {
            for solid in [true, false] {
                assert!(!color.matches_icon(10, 55, 864, |_, _| solid));
            }
        }
    }

    #[test]
    fn loading_flash_is_not_a_badge() {
        for value in [0, 120, 255] {
            assert!(!possible_badge(&vec![value; 400 * 160 * 4], 400, 640));
        }
    }

    #[test]
    fn ignores_reconnect_and_server_disconnect() {
        let log="2026-12-27 01:00:00.001|1|Info|network-connection|Disconnect (address: demo)
2026-12-27 01:00:00.002|1|Info|network-connection|Send disconnect (address: demo, reason: 0)
2026-12-27 01:00:00.002|1|Info|network-connection|Enter to the 'Disconnected' state (address: demo, reason: 0)
2026-12-27 01:00:00.003|1|Info|network-connection|Statistics (address: demo, rtt: 1)";
        assert!(parse_trigger(log).is_some());
        assert!(parse_trigger(&log.replace("reason: 0", "reason: 2")).is_none());
        assert!(parse_trigger(&log.replace("|Disconnect", "|Receive disconnect")).is_none());
        assert!(
            parse_trigger(&format!(
                "{log}\n|network-connection|Connect (address: demo)"
            ))
            .is_none()
        );
    }

    #[test]
    #[ignore = "requires a local EFT_LOGS directory, reads only log files"]
    fn replay_triggers() {
        let root = PathBuf::from(std::env::var_os("EFT_LOGS").unwrap());
        let raids = logs::scan(&root).unwrap();
        assert!(recent_network(&root).unwrap().exists());
        let mut hits = std::collections::HashSet::new();
        let mut triggers = 0;
        for dir in fs::read_dir(root).unwrap().flatten() {
            if !dir.file_type().unwrap().is_dir() {
                continue;
            }
            for f in fs::read_dir(dir.path()).unwrap().flatten() {
                if !f
                    .file_name()
                    .to_string_lossy()
                    .ends_with(" network-connection_000.log")
                {
                    continue;
                }
                let bytes = fs::read(f.path()).unwrap();
                for (i, _) in bytes.iter().enumerate().filter(|(_, b)| **b == b'\n') {
                    let tail = String::from_utf8_lossy(&bytes[(i + 1).saturating_sub(4096)..=i]);
                    if !tail
                        .lines()
                        .next_back()
                        .unwrap_or("")
                        .contains("|network-connection|Statistics (")
                    {
                        continue;
                    }
                    if let Some(t) = parse_trigger(&tail) {
                        triggers += 1;
                        if let Some(r) = matching_raid(&raids, t) {
                            hits.insert(&r.id);
                        }
                    }
                }
            }
        }
        println!(
            "{} raids, {} triggers, {} linked raids",
            raids.len(),
            triggers,
            hits.len()
        );
        assert!(!hits.is_empty());
        if let Some(last) = raids.iter().max_by_key(|r| r.started_at) {
            println!("Latest raid linked to trigger: {}", hits.contains(&last.id));
        }
    }

    pub(super) fn usage() -> (f64, usize, usize) {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetCurrentProcess, GetProcessTimes},
        };
        unsafe {
            let mut k = FILETIME::default();
            let mut u = FILETIME::default();
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            assert_ne!(
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut FILETIME::default(),
                    &mut FILETIME::default(),
                    &mut k,
                    &mut u
                ),
                0
            );
            assert_ne!(
                K32GetProcessMemoryInfo(
                    GetCurrentProcess(),
                    &mut m,
                    size_of::<PROCESS_MEMORY_COUNTERS>() as u32
                ),
                0
            );
            let ticks = |x: FILETIME| ((x.dwHighDateTime as u64) << 32) + x.dwLowDateTime as u64;
            (
                (ticks(k) + ticks(u)) as f64 / 10000.,
                m.WorkingSetSize / 1024,
                m.PeakWorkingSetSize / 1024,
            )
        }
    }

    #[test]
    fn fallback_without_colored_badge() {
        unsafe {
            STATS.take();
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let bmp = CreateBitmap(800, 600, 1, 32, std::ptr::null());
            let old = SelectObject(dc, bmp);
            let area = RECT {
                right: 800,
                bottom: 600,
                ..Default::default()
            };
            let mut next = Instant::now();
            PatBlt(dc, 0, 0, 800, 600, BLACKNESS);
            assert!(probe(dc, area, &mut next).is_none());
            PatBlt(dc, 0, 0, 800, 600, WHITENESS);
            assert!(probe(dc, area, &mut next).is_some_and(|f| !f.gray.is_empty()));
            assert!(probe(dc, area, &mut next).is_none());
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            let d = STATS.take();
            assert_eq!((d.copied, d.blank, d.candidate), (3, 1, 0));
        }
    }

    #[test]
    #[ignore = "wall-clock benchmark of the release capture loop on an in-memory Windows DC"]
    fn empty_screen_load() {
        unsafe {
            for (w, h) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let bmp = CreateBitmap(w, h, 1, 32, std::ptr::null());
                let old = SelectObject(dc, bmp);
                PatBlt(dc, 0, 0, w, h, BLACKNESS);
                GdiFlush();
                let mut count = 0;
                let before = usage();
                let start = Instant::now();
                let result = watch_result(
                    |fallback| {
                        count += 1;
                        std::hint::black_box(windows::ocr_enabled());
                        let frame = probe(
                            dc,
                            RECT {
                                right: w,
                                bottom: h,
                                ..Default::default()
                            },
                            fallback,
                        );
                        assert!(frame.is_none());
                        Some(frame)
                    },
                    WINDOW,
                );
                let elapsed = start.elapsed();
                let after = usage();
                assert!(result.is_none());
                println!(
                    "{w}x{h}: {count} in {elapsed:?}, CPU {:.2} ms, WS {} -> {} KiB, peak {} KiB",
                    after.0 - before.0,
                    before.1,
                    after.1,
                    after.2
                );
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
            }
        }
    }

    #[test]
    #[ignore = "requires EFT_RESULT_IMAGE and EFT_EXPECTED with a local test screenshot"]
    fn screenshot_ocr() -> winrt::core::Result<()> {
        use winrt::{Graphics::Imaging::*, Storage::Streams::InMemoryRandomAccessStream};
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let raw = fs::read(std::env::var_os("EFT_RESULT_IMAGE").unwrap()).unwrap();
        let stream = InMemoryRandomAccessStream::new()?;
        stream
            .WriteAsync(&CryptographicBuffer::CreateFromByteArray(&raw)?)?
            .join()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let w = decoder.PixelWidth()? as i32;
        let h = decoder.PixelHeight()? as i32;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &BitmapTransform::new()?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?
            .DetachPixelData()?;
        let expected = std::env::var("EFT_EXPECTED").unwrap();
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            assert!(!bits.is_null());
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            let old = SelectObject(dc, bmp);
            let single = |width, height| {
                let mut visible = true;
                watch_result(
                    |fallback| {
                        if !visible {
                            return None;
                        }
                        visible = false;
                        Some(probe(
                            dc,
                            RECT {
                                right: width,
                                bottom: height,
                                ..Default::default()
                            },
                            fallback,
                        ))
                    },
                    WINDOW,
                )
            };
            if std::env::var_os("EFT_BENCH").is_some() {
                let rect = RECT {
                    right: w,
                    bottom: h,
                    ..Default::default()
                };
                let start = Instant::now();
                let before = usage();
                let mut ticks = 0;
                let mut samples = Vec::new();
                let result = watch_result(
                    |fallback| {
                        samples.push(start.elapsed());
                        let visible = (4000..4100).contains(&start.elapsed().as_millis());
                        ticks += 1;
                        if start.elapsed().as_millis() > 4100 {
                            return None;
                        }
                        let mut area = rect;
                        // In the waiting phase sample the upper background of the same
                        // fixture instead of its results badge.
                        if !visible {
                            area.bottom = h / 2;
                        }
                        let frame = probe(dc, area, fallback);
                        if !visible {
                            assert!(frame.is_none());
                        }
                        Some(frame)
                    },
                    WINDOW,
                );
                let after = usage();
                println!(
                    "Wait+result: {:?}, CPU {:.2} ms, WS {} -> {} KiB, peak {} KiB",
                    start.elapsed(),
                    after.0 - before.0,
                    before.1,
                    after.1,
                    after.2
                );
                assert_eq!(result, Some(expected.as_str()));
                for ms in [50, 75, 100, 150, 200] {
                    let hits = (0..3800)
                        .filter(|i| {
                            let t = Duration::from_millis(*i);
                            samples
                                .iter()
                                .any(|at| *at >= t && *at < t + Duration::from_millis(ms))
                        })
                        .count();
                    println!("{} ms: {hits}/3800 offsets", ms);
                }
                println!(
                    "{ticks} polls, max gap {:?}",
                    samples.windows(2).map(|p| p[1] - p[0]).max()
                );
            }
            let start = Instant::now();
            let wanted = (expected != "none").then_some(expected.as_str());
            if std::env::var_os("EFT_CHECK_ICON").is_some() {
                let test_frame = probe(
                    dc,
                    RECT {
                        right: w,
                        bottom: h,
                        ..Default::default()
                    },
                    &mut Instant::now(),
                );
                let detected = test_frame
                    .and_then(|frame| frame.badge)
                    .and_then(|b| b.icon)
                    .map(StatusIcon::outcome);
                let screen = pages::screen(
                    dc,
                    RECT {
                        right: w,
                        bottom: h,
                        ..Default::default()
                    },
                );
                println!("visual {detected:?} {screen:?}");
                if let Ok(role) = std::env::var("EFT_ROLE") {
                    assert_eq!(screen.role, Some(role.as_str()));
                }
                if let Ok(level) = std::env::var("EFT_LEVEL") {
                    assert_eq!(screen.pmc_level, level.parse().ok());
                }
                if let Ok(xp) = std::env::var("EFT_XP") {
                    assert_eq!(screen.xp, Some(xp.parse().unwrap()));
                }
                assert_eq!(detected, wanted);
            }
            let actual = single(w, h);
            println!("{w}x{h} {actual:?} {:?}", start.elapsed());
            if let Ok(bounds) = std::env::var("EFT_GAME_RECT") {
                let b: Vec<i32> = bounds.split(',').map(|x| x.parse().unwrap()).collect();
                assert!(b[0] >= 0 && b[1] >= 0 && b[2] + b[0] <= w && b[3] + b[1] <= h);
                SetViewportOrgEx(dc, b[0], b[1], std::ptr::null_mut());
                let game = single(b[2], b[3]);
                println!("Game area {game:?}");
                assert_eq!(game, Some(expected.as_str()));
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            assert_eq!(actual, wanted);
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires local Windows Russian and English OCR packs"]
    fn windows_ocr_samples() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            let readers = engines();
            assert!(!readers.is_empty());
            for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
                for (title, status, expected) in [
                    ("РЕЙД ОКОНЧЕН", "Выжил", "survived"),
                    ("RAID ENDED", "Killed in Action", "killed"),
                    ("РЕЙД ОКОНЧЕН", "Убит в бою", "killed"),
                    ("RAID ENDED", "Survived", "survived"),
                ] {
                    let dc = CreateCompatibleDC(std::ptr::null_mut());
                    let bitmap = CreateBitmap(w, h, 1, 32, std::ptr::null());
                    let old = SelectObject(dc, bitmap);
                    PatBlt(dc, 0, 0, w, h, BLACKNESS);
                    let font = CreateFontW(
                        -h / 24,
                        0,
                        0,
                        0,
                        700,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        5,
                        0,
                        windows_sys::w!("Segoe UI"),
                    );
                    let prev = SelectObject(dc, font);
                    SetTextColor(dc, 0xffffff);
                    SetBkColor(dc, 0x101010);
                    for (y, text) in [(h / 15, title), (h / 2, status), (h * 2 / 3, "00:14:32")] {
                        let chars: Vec<_> = text.encode_utf16().collect();
                        TextOutW(dc, w / 3, y, chars.as_ptr(), chars.len() as i32);
                    }
                    let start = Instant::now();
                    let frame = read_frame(
                        dc,
                        RECT {
                            right: w,
                            bottom: h,
                            ..Default::default()
                        },
                    )
                    .unwrap();
                    let actual = readers.iter().find_map(|r| recognize(r, &frame).unwrap());
                    println!("{w} {status} {actual:?} {:?}", start.elapsed());
                    SelectObject(dc, prev);
                    SelectObject(dc, old);
                    DeleteObject(font);
                    DeleteObject(bitmap);
                    DeleteDC(dc);
                    assert_eq!(actual, Some(expected));
                    if w == 1280 && expected == "survived" {
                        // Text without matching badge/timer must not pass on one frame.
                        for count in [1, 2] {
                            let mut remaining = count;
                            let result = watch_result(
                                |_| {
                                    if remaining == 0 {
                                        return None;
                                    }
                                    remaining -= 1;
                                    Some(Some(Frame {
                                        gray: frame.gray.clone(),
                                        w: frame.w,
                                        h: frame.h,
                                        badge: None,
                                    }))
                                },
                                WINDOW,
                            );
                            assert_eq!(result, if count == 1 { None } else { Some(expected) });
                        }
                    }
                }
            }
        }
    }
}
