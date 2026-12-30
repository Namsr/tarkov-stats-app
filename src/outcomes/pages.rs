use super::*;
use crate::combat::{Confirm, Stats};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{SyncSender, sync_channel},
};

mod calibration;
pub(crate) use calibration::reset as reset_calibration;
struct Page {
    source: (i32, i32),
    offsets: std::cell::Cell<[i32; 3]>,
    w: i32,
    h: i32,
    badge: bool,
    gray: Vec<u8>,
}
impl Page {
    // Preserve native pixels at 1080p. Restrict the crop to the central post-raid UI.
    unsafe fn copy(src: HDC, r: RECT) -> Option<Self> {
        unsafe { Self::sample(src, r, None) }
    }
    unsafe fn sample(src: HDC, r: RECT, screen: Option<&mut Screen>) -> Option<Self> {
        unsafe {
            let width = r.right.min(r.bottom * 14 / 10);
            let height = r.bottom;
            // Keep the game UI centered and scaled by the game window height, not the desktop.
            if width <= 0 || height <= 0 {
                return None;
            }
            let (w, h) = (1512, (height * 1440 / width).clamp(1080, 3000));
            let dest_width = if width == height * 14 / 10 {
                w
            } else {
                (width * h / height).min(w)
            };
            let dc = CreateCompatibleDC(src);
            if dc.is_null() {
                return None;
            }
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
                src,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let mut result = None;
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bmp);
                if !old.is_null() {
                    SetStretchBltMode(dc, HALFTONE);
                    if dest_width < w {
                        std::ptr::write_bytes(bits.cast::<u8>(), 0, (w * h * 4) as usize);
                    }
                    if StretchBlt(
                        dc,
                        (w - dest_width) / 2,
                        0,
                        dest_width,
                        h,
                        src,
                        (r.right - width) / 2,
                        0,
                        width,
                        height,
                        SRCCOPY,
                    ) != 0
                        && GdiFlush() != 0
                    {
                        let px =
                            std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
                        let header = &px[..(w * h / 9 * 4) as usize];
                        if header
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .step_by(4)
                            .filter(|p| p[0].min(p[1]).min(p[2]) > 90)
                            .take(30)
                            .count()
                            >= 30
                        {
                            if let Some(s) = screen {
                                s.role = role(px, w as usize, 907);
                            }
                            result = Some(Page {
                                source: (r.right, r.bottom),
                                offsets: Default::default(),
                                badge: false,
                                w,
                                h,
                                gray: px
                                    .as_chunks::<4>()
                                    .0
                                    .iter()
                                    .map(|p| 255 - p[0].max(p[1]).max(p[2]))
                                    .collect(),
                            });
                        }
                    }
                    SelectObject(dc, old);
                }
                DeleteObject(bmp);
            }
            DeleteDC(dc);
            result
        }
    }
    fn words(&self, reader: &OcrEngine) -> winrt::core::Result<Vec<(i32, i32, String)>> {
        let buf = CryptographicBuffer::CreateFromByteArray(&self.gray)?;
        let bmp =
            SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Gray8, self.w, self.h)?;
        let res = reader.RecognizeAsync(&bmp)?.join()?;
        let mut words = vec![];
        for line in res.Lines()? {
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push((
                    (r.Y + r.Height / 2.) as i32,
                    r.X as i32,
                    word.Text()?.to_string(),
                ));
            }
        }
        Ok(words)
    }
    fn lines(&self, reader: &OcrEngine) -> winrt::core::Result<Vec<String>> {
        let words = self.words(reader)?;
        Ok(self.group_lines(words))
    }
    fn group_lines(&self, mut words: Vec<(i32, i32, String)>) -> Vec<String> {
        words.sort();
        let mut rows: Vec<Vec<_>> = vec![];
        let mut y0 = -100;
        for (y, x, s) in words {
            if y - y0 > self.h.min(907) / 85 {
                rows.push(vec![]);
                y0 = y
            }
            if let Some(row) = rows.last_mut() {
                row.push((x, s))
            }
        }
        rows.into_iter()
            .map(|mut row| {
                row.sort();
                row.into_iter()
                    .map(|(_, s)| s)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }
    fn save_crop(&self, end: DateTime<Utc>, kind: &str) -> Option<()> {
        if !windows::combat_enabled() || !(sheet::enabled() || windows::save_raid_screens()) {
            return None;
        }
        let dir =
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("TarkovStatsApp/Autoscreen");
        fs::create_dir_all(&dir).ok()?;
        let file = fs::File::create_new(dir.join(format!("{kind}-{}.png", end.timestamp_millis())))
            .ok()?;
        self.write_png(file)
    }
    fn write_png(&self, file: fs::File) -> Option<()> {
        let mut enc =
            png::Encoder::new(std::io::BufWriter::new(file), self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_compression(png::Compression::Fast);
        enc.write_header().ok()?.write_image_data(&self.gray).ok()?;
        Some(())
    }
}
fn signature(page: &Page) -> Vec<u8> {
    page.gray.iter().step_by(97).copied().collect()
}
fn changed(a: &[u8], b: &[u8]) -> bool {
    a.len() != b.len()
        || a.iter()
            .zip(b)
            .filter(|(x, y)| x.abs_diff(**y) >= 24)
            .take(a.len() / 250 + 1)
            .count()
            > a.len() / 250
}
pub struct Collector {
    previous: Vec<u8>,
    repeated: bool,
    tx: Option<SyncSender<(Instant, Page)>>,
    dropped: u32,
    worker: thread::JoinHandle<Stats>,
    next: Instant,
    last_sent: Option<Instant>,
    sent_badge: bool,
    pub done: Arc<AtomicBool>,
}
impl Collector {
    pub fn start(end: DateTime<Utc>, start: Instant) -> Self {
        let (tx, rx) = sync_channel::<(Instant, Page)>(if trace::enabled() { 3 } else { 8 });
        let done = Arc::new(AtomicBool::new(false));
        let finished = done.clone();
        let worker = thread::spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                return Stats::default();
            }
            let mut session = layout::Session::default();
            session.omit_details = !windows::combat_details_enabled();
            let mut flags = [false; 4];
            let mut seen = [false; 4];
            let mut unclassified = 0u16;
            let mut examples = 0;
            let mut previous = Vec::new();
            let readers = engines();
            let mut count = 0;
            let mut last_kind = "";
            let mut coverage = (0, false, None);
            let mut last_log = 0;
            let mut unknown = 0;
            let mut prior_unknown = Vec::new();
            let mut xp_frames = 0;
            let mut captures: [Vec<Vec<u8>>; 2] = Default::default();
            for (at, page) in rx {
                if !windows::combat_enabled() {
                    break;
                }
                count += 1;
                if sheet::enabled() {
                    if page.badge && !flags[2] {
                        flags[2] = page.save_crop(end, "outcome").is_some();
                    }
                    // Keep a few distinct candidates even when the heading fails OCR.
                    if examples < 6 && !page.badge {
                        let ink: Vec<bool> =
                            page.gray.iter().step_by(13).map(|p| *p < 95).collect();
                        let bright = ink.iter().filter(|p| **p).count();
                        if bright > ink.len() / 400
                            && (previous.len() != ink.len()
                                || ink.iter().zip(&previous).filter(|(a, b)| a != b).count()
                                    > bright / 2)
                            && page
                                .save_crop(end, &format!("candidate-{examples}"))
                                .is_some()
                        {
                            previous = ink;
                            examples += 1;
                        }
                    }
                }
                let kind = session.observe(&page, &readers);
                match kind {
                    "outcome" => seen[0] = true,
                    "kills" => seen[1] = true,
                    "stats" => seen[2] = true,
                    "end" => seen[3] = true,
                    "" => unclassified = unclassified.saturating_add(1),
                    _ => {}
                }
                let elapsed = at.saturating_duration_since(start).as_millis();
                if trace::enabled() && coverage != session.coverage() {
                    coverage = session.coverage();
                    diagnostic(format_args!(
                        "list elapsed_ms={elapsed} unique={} scroll={} bottom={:?}",
                        coverage.0, coverage.1, coverage.2
                    ));
                }
                if kind != last_kind || count == 1 || elapsed >= last_log + 5000 {
                    let state = if kind.is_empty() {
                        "unclassified"
                    } else {
                        kind
                    };
                    diagnostic(format_args!(
                        "page={state} elapsed_ms={elapsed} ready_ms={} latency_ms={}",
                        start.elapsed().as_millis(),
                        at.elapsed().as_millis()
                    ));
                    last_kind = kind;
                    last_log = elapsed;
                }
                if let Some(i) = ["kills", "stats", "outcome", "end"]
                    .iter()
                    .position(|k| *k == kind)
                    && !flags[i]
                    && page.save_crop(end, kind).is_some()
                {
                    flags[i] = true;
                }
                if kind.is_empty()
                    && unknown < 12
                    && (page.badge || flags.iter().any(|v| *v))
                    && windows::save_raid_screens()
                {
                    let key = signature(&page);
                    if changed(&key, &prior_unknown)
                        && page
                            .save_crop(end, &format!("unknown-{unknown:02}-{elapsed:06}"))
                            .is_some()
                    {
                        prior_unknown = key;
                        unknown += 1;
                    }
                }
                if kind == "end" {
                    xp_frames += 1;
                    if xp_frames == 2 && windows::save_raid_screens() {
                        page.save_crop(end, "end-repeat");
                    }
                }
                if matches!(kind, "stats" | "end") && windows::save_raid_screens() {
                    let saved = &mut captures[usize::from(kind == "end")];
                    if saved.len() < 12 {
                        let (x, y, w) = if kind == "stats" {
                            (295, 180, 505)
                        } else {
                            (445, 315, 495)
                        };
                        let key: Vec<u8> = page
                            .gray
                            .chunks(page.w as usize)
                            .skip(y)
                            .take((page.h - 285).max(0) as usize)
                            .step_by(4)
                            .flat_map(|line| {
                                line.iter()
                                    .skip(x)
                                    .take(w)
                                    .step_by(5)
                                    .map(|p| if *p < 185 { 255 } else { 0 })
                            })
                            .collect();
                        if saved.iter().all(|other| changed(&key, other)) {
                            if !saved.is_empty() {
                                page.save_crop(
                                    end,
                                    &format!("{kind}-scroll-{:02}-{elapsed:06}", saved.len()),
                                );
                            }
                            saved.push(key);
                        }
                    }
                }
                if kind == "menu" {
                    finished.store(true, Ordering::Release);
                    break;
                }
            }
            if (trace::enabled() || windows::save_raid_screens())
                && let Some(long) = session.strip_sheet()
            {
                long.save_crop(end, "list");
            }
            let expected = session.expected_rows();
            let mut stats = session.finish();
            stats.record_capture(seen, unclassified, expected);
            if trace::enabled() {
                diagnostic(format_args!(
                    "list_total={:?} classified_rows={}",
                    stats.kills,
                    stats.victims.len()
                ));
            }
            diagnostic(format_args!(
                "pages={count} rows={} metrics={} candidates={examples} unknown={unknown} crops={flags:?}",
                stats.victims.len(),
                stats.has_numbers()
            ));
            drop(readers);
            unsafe {
                winrt::Win32::System::WinRT::RoUninitialize();
            }
            stats
        });
        Self {
            tx: Some(tx),
            worker,
            next: Instant::now(),
            last_sent: None,
            previous: Vec::new(),
            repeated: false,
            sent_badge: false,
            dropped: 0,
            done,
        }
    }
    pub fn sample(
        &mut self,
        src: HDC,
        r: RECT,
        badge: bool,
        signal: sheet::Signal,
        at: Instant,
        valid: impl FnOnce() -> bool,
    ) -> &'static str {
        // Preserve rapid page transitions while coalescing minor changes during scrolling.
        let refresh = signal.refresh
            && (signal.delta >= 450
                || self
                    .last_sent
                    .is_none_or(|t| at.saturating_duration_since(t) >= Duration::from_millis(150)));
        if (at < self.next && !refresh && (!badge || self.sent_badge))
            || self.done.load(Ordering::Acquire)
        {
            return "skip";
        }
        self.next = at
            + Duration::from_millis(if trace::enabled() && !refresh {
                1000
            } else {
                if trace::enabled() { 300 } else { 65 }
            });
        if windows::combat_enabled()
            && let Some(mut page) = unsafe { Page::copy(src, r) }
            && valid()
            && let Some(tx) = &self.tx
        {
            let key = if trace::enabled() {
                Vec::new()
            } else {
                signature(&page)
            };
            let same = !key.is_empty()
                && !refresh
                && (!badge || self.sent_badge)
                && !changed(&key, &self.previous);
            if same && self.repeated {
                return "skip";
            }
            // XP can replace a spinner after outcome detection has stopped.
            // Reuse the captured page only while the result timer matches.
            STATS.with_borrow_mut(|d| {
                if d.screen.xp.is_none() && d.screen.seconds.is_some() {
                    let (seconds, xp) = page.numbers();
                    d.screen.observe_xp(seconds, xp);
                }
            });
            page.badge = badge;
            if tx.try_send((at, page)).is_ok() {
                self.previous = key;
                self.repeated = same;
                self.last_sent = Some(at);
                self.sent_badge |= badge;
                return "queued";
            }
            self.dropped += 1;
            return "full";
        }
        "no_header"
    }
    pub fn finish(mut self, app: &Shared, root: &Path, end: DateTime<Utc>, notify: bool) {
        drop(self.tx.take());
        diagnostic(format_args!("page_queue_drops={}", self.dropped));
        let Ok(mut stats) = self.worker.join() else {
            return;
        };
        let screen = STATS.with_borrow(|d| d.screen);
        if let Some(c) = &mut stats.capture {
            c.dropped = u16::try_from(self.dropped).unwrap_or(u16::MAX);
            if screen.seconds.is_some() && screen.role.is_some() {
                c.pages[0] = 3;
            } else if screen.seconds.is_some() || screen.role.is_some() {
                c.pages[0] = 2;
            }
        }
        stats.xp = stats.xp.or(screen.xp);
        stats.pmc_level = screen.pmc_level;
        if screen.role == Some("scav") {
            stats.progress = None;
        }
        if screen.role == Some("pmc")
            && let Some(progress) = &stats.progress
        {
            stats.pmc_level = Some(progress.level);
        }
        if !windows::combat_details_enabled() {
            stats.killer = None;
            stats.killer_type = None;
            stats.killer_id = None;
            stats.killer_reportable = false;
            stats.killer_matched = false;
            for kill in &mut stats.details {
                kill.name = None;
                kill.npc_id = None;
                kill.weapon = None;
                kill.distance = None;
            }
        }
        let empty = !stats.has_numbers()
            && stats.victims.is_empty()
            && stats.fatal_hit.is_none()
            && stats.killer.is_none();
        if (empty && stats.capture.is_none()) || !windows::combat_enabled() {
            return;
        }
        let Ok(raids) = logs::scan(root) else { return };
        let Some(raid) = matching_raid(&raids, end) else {
            return;
        };
        if let Ok(mut state) = app.lock()
            && crate::save(&mut state.db, vec![raid.clone()]).is_ok()
            && let Ok(json) = serde_json::to_string(&stats)
        {
            let saved = state
                .db
                .execute(
                    "INSERT INTO raid_combat(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE raid_combat.data<>excluded.data AND NOT ?3",
                    rusqlite::params![raid.id,json,empty],
                )
                .is_ok_and(|n|n>0);
            if saved && notify && !empty {
                crate::chime::notify();
            }
            diagnostic(format_args!("combat_saved={saved}"));
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "uses Windows OCR and a synthetic results table"]
fn windows_pages() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let bmp = CreateBitmap(1920, 1080, 1, 32, std::ptr::null());
        let old = SelectObject(dc, bmp);
        let font = CreateFontW(
            -32,
            0,
            0,
            0,
            600,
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
        SetBkColor(dc, 0);
        let readers = engines();
        for (english, rows) in [
            (
                true,
                [
                    "RAID ENDED",
                    "Kill list",
                    "1   00:01:23   Player   USEC",
                    "2   00:02:34   Second   BEAR",
                ],
            ),
            (
                false,
                [
                    "РЕЙД ОКОНЧЕН",
                    "Израсходовано патронов   34",
                    "Попаданий    12",
                    "Пройдено     825 м",
                ],
            ),
        ] {
            PatBlt(dc, 0, 0, 1920, 1080, BLACKNESS);
            for (i, s) in rows.iter().enumerate() {
                let chars: Vec<_> = s.encode_utf16().collect();
                TextOutW(
                    dc,
                    600,
                    35 + i as i32 * 85,
                    chars.as_ptr(),
                    chars.len() as i32,
                );
            }
            let page = Page::copy(
                dc,
                RECT {
                    right: 1920,
                    bottom: 1080,
                    ..Default::default()
                },
            )
            .unwrap();
            let success = readers.iter().any(|reader| {
                let lines = page.lines(reader).unwrap();
                let stats = Stats::parse(&lines);
                println!("{lines:?} {stats:?}");
                if english {
                    stats.victims == ["USEC", "BEAR"]
                } else {
                    stats.shots == Some(34) && stats.hits == Some(12) && stats.meters == Some(825)
                }
            });
            assert!(success)
        }
        SelectObject(dc, prev);
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteObject(bmp);
        DeleteDC(dc);
        drop(readers);
        winrt::Win32::System::WinRT::RoUninitialize();
    }
}

mod layout;

mod digits;

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Screen {
    pub role: Option<&'static str>,
    pub seconds: Option<u32>,
    pub xp: Option<u32>,
    pub pmc_level: Option<u32>,
}

impl Screen {
    fn observe_xp(&mut self, seconds: Option<u32>, xp: Option<u32>) {
        if seconds.is_some() && self.seconds == seconds && self.xp.is_none() {
            self.xp = xp;
        }
    }
}

#[test]
fn delayed_xp_requires_matching_result_timer() {
    let mut screen = Screen {
        seconds: Some(54),
        ..Default::default()
    };
    screen.observe_xp(None, Some(99));
    screen.observe_xp(Some(55), Some(99));
    screen.observe_xp(Some(54), None);
    assert_eq!(screen.xp, None);
    screen.observe_xp(Some(54), Some(0));
    screen.observe_xp(Some(54), Some(168));
    assert_eq!(screen.xp, Some(0));
}

// The result header combines a level emblem and a gold EXP tag for a PMC.
// A scav has a silver EXP tag and no level. Never infer a scav from absence alone.
fn role(pixels: &[u8], w: usize, h: usize) -> Option<&'static str> {
    let mut emblem = 0;
    let mut gold = 0;
    let mut silver = 0;
    let sample = |x: usize, y: usize| {
        let i = 4 * ((y * h / 907) * w + x * w / 1512);
        (pixels[i + 2], pixels[i + 1], pixels[i])
    };
    for y in 130..221 {
        for x in 466..661 {
            let (r, g, b) = sample(x, y);
            emblem += i32::from(r.max(g).max(b) > 100);
        }
    }
    for y in 731..765 {
        for x in 660..751 {
            let (r, g, b) = sample(x, y);
            gold += i32::from(r > 110 && r.saturating_sub(b) > 45 && g > b);
            silver += i32::from(r.min(g).min(b) > 112 && r.max(g).max(b) - r.min(g).min(b) < 40);
        }
    }
    match (emblem, gold, silver) {
        (1100.., 250.., _) => Some("pmc"),
        (0..=300, 0..=60, 350..) => Some("scav"),
        _ => None,
    }
}
pub(super) fn screen(dc: HDC, r: RECT) -> Screen {
    let mut info = Screen::default();
    if let Some(p) = unsafe { Page::sample(dc, r, Some(&mut info)) } {
        (info.seconds, info.xp) = p.numbers();
        if info.role == Some("pmc") {
            info.pmc_level = p.pmc_level();
        }
    }
    info
}
