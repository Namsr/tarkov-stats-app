//! Explicit, time-limited development measurements on the validated game DC.
use super::*;
use std::io::{BufWriter, Write};
use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
    mpsc::{SyncSender, sync_channel},
};
pub const LIMIT: Duration = Duration::from_secs(600);
pub fn enabled() -> bool {
    static OPT: OnceLock<bool> = OnceLock::new();
    sheet::enabled()
        && *OPT.get_or_init(|| std::env::var("TARKOV_STATS_TIMINGS").as_deref() == Ok("1"))
}
static BYTES: AtomicU64 = AtomicU64::new(0);
const BUDGET: u64 = 1024 * 1024 * 1024;
struct Shot {
    ms: u128,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
}
impl Shot {
    fn copy(src: HDC, r: RECT, ms: u128) -> Option<Self> {
        let (w, h) = (r.right, r.bottom);
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 9_000_000 {
            return None;
        }
        unsafe {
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
            let mut shot = None;
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bmp);
                if !old.is_null() {
                    if BitBlt(dc, 0, 0, w, h, src, 0, 0, SRCCOPY) != 0 && GdiFlush() != 0 {
                        let pixels =
                            std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize)
                                .to_vec();
                        shot = Some(Self {
                            ms,
                            w: w as u32,
                            h: h as u32,
                            pixels,
                        });
                    }
                    SelectObject(dc, old);
                }
            }
            DeleteObject(bmp);
            DeleteDC(dc);
            shot
        }
    }
    fn save(self, dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
        let mut rgb = Vec::with_capacity(self.pixels.len() / 4 * 3);
        for p in self.pixels.chunks_exact(4) {
            rgb.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, self.w, self.h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_compression(png::Compression::Fast);
        {
            let mut writer = enc.write_header()?;
            writer.write_image_data(&rgb)?;
            writer.finish()?;
        }
        BYTES
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |b| {
                (b + bytes.len() as u64 <= BUDGET).then_some(b + bytes.len() as u64)
            })
            .map_err(|_| "session budget")?;
        fs::File::create_new(dir.join(format!("frame-{:07}.png", self.ms)))?.write_all(&bytes)?;
        Ok(bytes.len())
    }
}
pub(super) fn select_full(
    last: Option<u128>,
    ms: u128,
    bright: usize,
    badge: bool,
    gap: u128,
) -> bool {
    last.is_none_or(|prev| badge || (bright >= 10 && ms.saturating_sub(prev) >= gap))
}
pub struct Trace {
    tx: Option<SyncSender<Shot>>,
    worker: thread::JoinHandle<(usize, usize)>,
    log: BufWriter<fs::File>,
    last: u128,
    last_saved: Option<u128>,
    attempts: usize,
    missed: usize,
}
impl Trace {
    pub fn start(end: DateTime<Utc>) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("TarkovStatsApp/Autoscreen")
            .join(format!("timing-{}", end.timestamp_millis()));
        fs::create_dir_all(&dir).ok()?;
        let mut log = BufWriter::new(fs::File::create_new(dir.join("frames.csv")).ok()?);
        writeln!(
            log,
            "elapsed_ms,gap_ms,background,changed_pixels,bright_pixels,badge,full,ocr"
        )
        .ok()?;
        let (tx, rx) = sync_channel::<Shot>(2);
        let worker = thread::Builder::new()
            .name("diagnostic-png".into())
            .spawn(move || {
                let (mut saved, mut failed) = (0, 0);
                for shot in rx {
                    if enabled() && windows::capture_enabled() && shot.save(&dir).is_ok() {
                        saved += 1
                    } else {
                        failed += 1
                    }
                }
                (saved, failed)
            })
            .ok()?;
        Some(Self {
            tx: Some(tx),
            worker,
            log,
            last: 0,
            last_saved: None,
            attempts: 0,
            missed: 0,
        })
    }
    pub fn sample(
        &mut self,
        src: HDC,
        r: RECT,
        ms: u128,
        signal: sheet::Signal,
        background: bool,
        badge: bool,
        ocr: &str,
        valid: impl FnOnce() -> bool,
    ) {
        let mut full = "skip";
        if signal.save
            && select_full(self.last_saved, ms, signal.bright, badge, 150)
            && self.attempts < 96
            && BYTES.load(Ordering::Relaxed) < BUDGET
        {
            if let Some(shot) = Shot::copy(src, r, ms)
                && valid()
                && self.tx.as_ref().is_some_and(|tx| tx.try_send(shot).is_ok())
            {
                full = "queued";
                self.last_saved = Some(ms);
                self.attempts += 1;
            } else {
                full = "miss";
                self.missed += 1;
            }
        }
        let gap = ms.saturating_sub(self.last);
        self.last = ms;
        let _ = writeln!(
            self.log,
            "{ms},{gap},{background},{},{},{badge},{full},{ocr}",
            signal.delta, signal.bright
        );
        if signal.save {
            let _ = self.log.flush();
        }
    }
    pub fn finish(mut self) {
        drop(self.tx.take());
        let _ = self.log.flush();
        if let Ok((saved, failed)) = self.worker.join() {
            diagnostic(format_args!(
                "full_saved={saved} write_failed={failed} missed={} session_bytes={}",
                self.missed,
                BYTES.load(Ordering::Relaxed)
            ));
        }
    }
}

#[test]
#[ignore = "simulates a slow load, held result and a fast page in memory"]
fn timing_sequence() {
    assert!(enabled());
    let mut sheet = sheet::Sheet::new(Instant::now());
    let r = RECT {
        right: 1920,
        bottom: 1080,
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let bmp = CreateBitmap(1920, 1080, 1, 32, std::ptr::null());
        let old = SelectObject(dc, bmp);
        let mut saved = vec![];
        for (t, white) in [
            (0, false),
            (100, false),
            (200, false),
            (90001, false),
            (140000, true),
            (140200, true),
            (340000, true),
            (340070, false),
            (340140, true),
            (600001, false),
        ] {
            PatBlt(
                dc,
                0,
                0,
                r.right,
                r.bottom,
                if white { WHITENESS } else { BLACKNESS },
            );
            sheet.simulate_time(t);
            let sig = sheet.sample(dc, r, || true);
            if sig.save {
                saved.push(t);
            }
            if t == 140000 {
                let shot = Shot::copy(dc, r, t as u128).unwrap();
                assert_eq!(shot.pixels.len(), 1920 * 1080 * 4);
                assert_eq!(&shot.pixels[..3], &[255, 255, 255]);
                let dir = std::env::temp_dir().join(format!("app-trace-{}", std::process::id()));
                fs::create_dir(&dir).unwrap();
                let bytes = shot.save(&dir).unwrap();
                let file = dir.join("frame-0140000.png");
                let reader =
                    png::Decoder::new(std::io::BufReader::new(fs::File::open(&file).unwrap()))
                        .read_info()
                        .unwrap();
                assert_eq!(reader.info().size(), (1920, 1080));
                drop(reader);
                fs::remove_file(file).unwrap();
                fs::remove_dir(dir).unwrap();
                println!("synthetic 1080p png bytes={bytes}");
            }
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        println!("simulated times of selected frames {saved:?}");
        assert_eq!(saved, [0, 200, 140000, 140200, 340070, 340140]);
    }
}

#[test]
#[ignore = "benchmark diagnostic PNG copy and save on a local game timeline"]
fn bench_full_frames() {
    use super::tests::usage;
    let root = PathBuf::from(std::env::var_os("EFT_TIMELINE").unwrap());
    let dir = std::env::temp_dir().join(format!("app-bench-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let timeline = fs::read_to_string(root.join("frames.csv")).unwrap();
    let mut frames = vec![];
    let mut last = None;
    let rect = RECT {
        right: 1920,
        bottom: 1080,
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        for line in timeline.lines().skip(1) {
            let c = line.split(',').collect::<Vec<_>>();
            if c[6] != "queued" {
                continue;
            }
            let ms: u128 = c[0].parse().unwrap();
            let keep = select_full(last, ms, c[4].parse().unwrap(), c[5] == "true", 150);
            if keep {
                last = Some(ms);
            }
            let file = fs::File::open(root.join(format!("frame-{ms:07}.png"))).unwrap();
            let mut reader = png::Decoder::new(std::io::BufReader::new(file))
                .read_info()
                .unwrap();
            assert_eq!(reader.info().size(), (1920, 1080));
            let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut rgb).unwrap();
            assert_eq!(info.color_type, png::ColorType::Rgb);
            let mut bgra = Vec::with_capacity(1920 * 1080 * 4);
            for p in rgb.chunks_exact(3) {
                bgra.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
            let bmp = CreateBitmap(1920, 1080, 1, 32, bgra.as_ptr().cast());
            assert!(!bmp.is_null());
            frames.push((ms, bmp, keep));
        }
        assert!(!frames.is_empty());
        for reduced in [
            false, true, true, false, false, true, true, false, false, true, true, false,
        ] {
            let mut files = vec![];
            let mut bytes = 0;
            let start = Instant::now();
            let cpu = usage().0;
            for &(ms, bmp, keep) in &frames {
                if reduced && !keep {
                    continue;
                }
                let old = SelectObject(dc, bmp);
                assert!(!old.is_null());
                let shot = Shot::copy(dc, rect, ms).unwrap();
                SelectObject(dc, old);
                bytes += shot.save(&dir).unwrap();
                files.push(dir.join(format!("frame-{ms:07}.png")));
            }
            println!(
                "png reduced={reduced} count={} bytes={bytes} cpu_ms={} wall_ms={}",
                files.len(),
                usage().0 - cpu,
                start.elapsed().as_millis()
            );
            for file in files {
                fs::remove_file(file).unwrap();
            }
        }
        for (_, bmp, _) in frames {
            DeleteObject(bmp);
        }
        DeleteDC(dc);
    }
    fs::remove_dir(dir).unwrap();
}
