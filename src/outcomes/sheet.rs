//! Optional local contact sheets for a single diagnostic session.
use super::*;
use std::sync::OnceLock;
const W: usize = 320;
const H: usize = 202;
const COLS: usize = 4;
const INTERVAL_MS: u128 = 250;

pub(crate) fn enabled() -> bool {
    if !crate::windows::combat_details_enabled() {
        return false;
    }
    static START: OnceLock<Option<Instant>> = OnceLock::new();
    START
        .get_or_init(|| {
            if std::env::var("TARKOV_STATS_CONTACT_SHEETS").as_deref() != Ok("1") {
                return None;
            }
            let cap = Duration::from_secs(6 * 3600);
            let remaining = match std::env::var("TARKOV_STATS_SHEET_END") {
                Ok(v) => Duration::from_secs(
                    u64::try_from(v.parse::<i64>().ok()?.checked_sub(Utc::now().timestamp())?)
                        .ok()?,
                )
                .min(cap),
                Err(_) => cap,
            };
            Some(Instant::now() + remaining)
        })
        .is_some_and(|deadline| Instant::now() < deadline)
}

#[derive(Default, Clone, Copy)]
pub(super) struct Signal {
    pub delta: usize,
    pub bright: usize,
    pub save: bool,
    pub refresh: bool,
}
fn diff(image: &[u8], prev: &[u8]) -> (usize, usize) {
    let mut changed = 0;
    let mut bright = 0;
    for (i, p) in image.chunks_exact(4).enumerate() {
        let v = p[0].max(p[1]).max(p[2]);
        bright += usize::from(v > 90);
        if prev.len() == image.len() {
            let q = &prev[i * 4..];
            changed += usize::from(v.abs_diff(q[0].max(q[1]).max(q[2])) >= 24);
        }
    }
    (changed, bright)
}
pub(super) struct Sheet {
    start: Instant,
    next: u128,
    count: usize,
    pixels: Vec<u8>,
    failed: usize,
    last: Vec<u8>,
    last_ms: u128,
    settle: Option<u128>,
    recent: std::collections::VecDeque<u128>,
}
impl Sheet {
    #[cfg(test)]
    pub(super) fn simulate_time(&mut self, ms: u64) {
        self.start = Instant::now()
            .checked_sub(Duration::from_millis(ms))
            .unwrap();
    }
    #[cfg(test)]
    pub(super) fn len_for_test(&self) -> usize {
        self.count
    }
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            next: 0,
            count: 0,
            pixels: Vec::new(),
            failed: 0,
            last: Vec::new(),
            last_ms: 0,
            settle: None,
            recent: Default::default(),
        }
    }
    pub fn resume(&mut self) {
        self.next = 0;
        self.last.clear();
    }
    pub fn sample(&mut self, src: HDC, r: RECT, still_valid: impl FnOnce() -> bool) -> Signal {
        let t = self.start.elapsed().as_millis();
        let detailed = trace::enabled();
        if (!detailed && t < self.next) || t >= trace::LIMIT.as_millis() {
            return Signal::default();
        }
        self.next = (t / INTERVAL_MS + 1) * INTERVAL_MS;
        let stamp = chrono::Local::now().format("%H:%M:%S%.3f").to_string();
        let Some(tile) = thumbnail(
            src,
            r,
            &format!("{stamp}     +{}.{:03} s", t / 1000, t % 1000),
        ) else {
            self.failed += 1;
            return Signal::default();
        };
        if !still_valid() {
            return Signal::default();
        }
        let image = &tile[..W * 180 * 4];
        let age = t.saturating_sub(self.last_ms);
        let mut signal = Signal::default();
        if detailed {
            (signal.delta, signal.bright) = diff(image, &self.last);
            let first = self.last.is_empty();
            let changed = first || signal.delta >= 90;
            let settled = self.settle.is_some_and(|at| t >= at);
            if changed {
                self.settle = Some(t + 180);
            } else if settled {
                self.settle = None;
            }
            signal.refresh = changed || settled;
            while self
                .recent
                .front()
                .is_some_and(|a| t.saturating_sub(*a) >= 2000)
            {
                self.recent.pop_front();
            }
            signal.save = first || (signal.refresh && self.recent.len() < 8);
            if signal.save {
                self.recent.push_back(t);
            }
            if !first && !settled && age < 5000 && (!changed || (age < 100 && signal.delta < 450)) {
                return signal;
            }
        } else if age < 5000 && self.last == image {
            return signal;
        }
        self.last_ms = t;
        self.last.clear();
        self.last.extend_from_slice(image);
        if self.count < 360 {
            self.push(&tile);
        }
        signal
    }
    fn push(&mut self, tile: &[u8]) {
        let col = self.count % COLS;
        let start = (self.count / COLS) * COLS * H * W * 3;
        if col == 0 {
            self.pixels.resize(start + COLS * H * W * 3, 16)
        }
        for (y, line) in tile.chunks_exact(W * 4).enumerate() {
            let at = start + (y * COLS + col) * W * 3;
            for (dst, src) in self.pixels[at..at + W * 3]
                .chunks_exact_mut(3)
                .zip(line.chunks_exact(4))
            {
                dst.copy_from_slice(&[src[2], src[1], src[0]]);
            }
        }
        self.count += 1;
    }
    pub fn finish(self, end: DateTime<Utc>) {
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let dir = PathBuf::from(base)
            .join("TarkovStatsApp")
            .join("Autoscreen");
        let status = if self.count == 0 {
            "empty"
        } else if !windows::capture_enabled() {
            "disabled"
        } else if self.write(&dir, end.timestamp_millis()).is_ok() {
            "saved"
        } else {
            "write_failed"
        };
        diagnostic(format_args!(
            "sheet end={end} thumbnails={} failed={} status={status}",
            self.count, self.failed
        ));
    }
    fn write(&self, dir: &Path, key: i64) -> Result<(), Box<dyn std::error::Error>> {
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(
            &mut bytes,
            (COLS * W) as u32,
            (self.count.div_ceil(COLS) * H) as u32,
        );
        enc.set_color(png::ColorType::Rgb);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("raid-{key}.png"));
        if path.exists() {
            return Ok(());
        }
        use std::io::Write;
        fs::File::create_new(path)?.write_all(&bytes)?;
        Ok(())
    }
}

// Use the same game client DC as OCR, never a screen DC. Preserve aspect ratio.
fn thumbnail(src: HDC, r: RECT, caption: &str) -> Option<Vec<u8>> {
    if src.is_null() || r.right <= 0 || r.bottom <= 0 {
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
                biWidth: W as i32,
                biHeight: -(H as i32),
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
                let scale = (320. / r.right as f64).min(180. / r.bottom as f64);
                let w = (r.right as f64 * scale).round() as i32;
                let h = (r.bottom as f64 * scale).round() as i32;
                PatBlt(dc, 0, 0, W as i32, H as i32, BLACKNESS);
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
                let ok = StretchBlt(
                    dc,
                    (320 - w) / 2,
                    (180 - h) / 2,
                    w,
                    h,
                    src,
                    0,
                    0,
                    r.right,
                    r.bottom,
                    SRCCOPY,
                );
                SetBkColor(dc, 0);
                SetTextColor(dc, 0xffffff);
                let label: Vec<_> = caption.encode_utf16().collect();
                if ok != 0
                    && TextOutW(dc, 6, 183, label.as_ptr(), label.len() as i32) != 0
                    && GdiFlush() != 0
                {
                    result =
                        Some(std::slice::from_raw_parts(bits.cast::<u8>(), W * H * 4).to_vec());
                }
                SelectObject(dc, old);
            }
        }
        DeleteObject(bmp);
        DeleteDC(dc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_layout_preserves_diagnostics() {
        let dir = std::env::temp_dir().join(format!("ts-sheet-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut sheet = Sheet::new(Instant::now());
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let bmp = CreateBitmap(800, 600, 1, 32, std::ptr::null());
            let old = SelectObject(dc, bmp);
            for i in 0..5 {
                PatBlt(
                    dc,
                    0,
                    0,
                    800,
                    600,
                    if i % 2 == 0 { WHITENESS } else { BLACKNESS },
                );
                sheet.start = Instant::now() - Duration::from_millis(i * 250);
                sheet.sample(
                    dc,
                    RECT {
                        right: 800,
                        bottom: 600,
                        ..Default::default()
                    },
                    || true,
                );
                assert_eq!(sheet.count, i as usize + 1);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
        assert_eq!(sheet.pixels.len(), 2 * COLS * W * H * 3);
        assert_eq!(sheet.pixels[150 * 3], 255);
        assert_eq!(sheet.pixels[(W + 150) * 3], 0);
        assert_eq!(sheet.pixels[(H * W * COLS + 150) * 3], 255);
        assert!(
            sheet.pixels[180 * W * COLS * 3..H * W * COLS * 3]
                .iter()
                .any(|&v| v > 0)
        );
        for n in 0..6 {
            sheet.write(&dir, 1800000000000 + n).unwrap()
        }
        let data = fs::read(dir.join("raid-1800000000005.png")).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgb).unwrap();
        assert_eq!(rgb, sheet.pixels);
        assert!(dir.join("raid-1800000000000.png").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 6);
        for n in 0..6 {
            fs::remove_file(dir.join(format!("raid-180000000000{n}.png"))).unwrap()
        }
        fs::remove_dir(dir).unwrap();
    }
}
