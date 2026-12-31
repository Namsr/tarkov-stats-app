use super::*;
mod death;
impl Page {
    // Older saved pages end at 84% of the screen.
    fn scale_height(&self) -> i32 {
        if self.h >= 1080 && self.w == 1512 {
            907
        } else {
            self.h
        }
    }
    fn region(&self, x: i32, y: i32, w: i32, h: i32, k: i32) -> Self {
        let [dx, dy, nick] = self.offsets.get();
        let x = x + if x == 513 { nick } else { dx };
        let y = y + dy;
        let mut gray = Vec::with_capacity((w * h * k * k) as usize);
        for j in 0..h * k {
            let sy = ((y * k + j) * self.scale_height() / (907 * k)).clamp(0, self.h - 1);
            for i in 0..w * k {
                let sx = ((x * k + i) * self.w / (1512 * k)).clamp(0, self.w - 1);
                gray.push(self.gray[(sy * self.w + sx) as usize]);
            }
        }
        Page {
            gray,
            w: w * k,
            h: h * k,
            source: (0, 0),
            offsets: Default::default(),
            badge: false,
        }
    }
}

fn runs(n: i32, mut ink: impl FnMut(i32) -> bool) -> Vec<(i32, i32)> {
    let mut start = None;
    let mut result = vec![];
    for i in 0..=n {
        if i < n && ink(i) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            result.push((s, i));
        }
    }
    result
}
impl Page {
    fn at(&self, x: i32, y: i32) -> u8 {
        self.gray[(y * self.w + x) as usize]
    }
    fn digits(&self, t: u8, index: bool, timer: bool) -> Option<String> {
        let mut out = String::new();
        let mut colons = 0;
        for (l, r) in runs(self.w, |x| (0..self.h).any(|y| self.at(x, y) < t)) {
            let rows = runs(self.h, |y| (l..r).any(|x| self.at(x, y) < t));
            let top = rows.first()?.0;
            let bottom = rows.last()?.1;
            if !index && r - l <= 4 && rows.len() == 2 && matches!(out.len(), 2 | 4) {
                colons += 1;
                continue;
            }
            if bottom - top < 13 || r - l < 5 || r - l > 25 {
                return None;
            }
            out.push(self.classify(
                l,
                r,
                top,
                bottom,
                t,
                if index {
                    &digits::MASKS[..10]
                } else {
                    digits::MASKS
                },
            )?);
        }
        if (timer && (out.len() != 6 || colons != 2)) || (!timer && colons != 0) {
            return None;
        }
        Some(out)
    }
    fn classify(
        &self,
        l: i32,
        r: i32,
        top: i32,
        bottom: i32,
        t: u8,
        masks: &[(u32, u128)],
    ) -> Option<char> {
        let mut mask = 0u128;
        for j in 0..12 {
            for i in 0..8 {
                let x = l + (2 * i + 1) * (r - l) / 16;
                let y = top + (2 * j + 1) * (bottom - top) / 24;
                mask = (mask << 1) | u128::from(self.at(x, y) < t);
            }
        }
        let mut scores = [100; 10];
        for &(d, v) in masks {
            scores[d as usize] = scores[d as usize].min((mask ^ v).count_ones());
        }
        let (digit, &score) = scores.iter().enumerate().min_by_key(|s| s.1)?;
        if score > 20 || scores.iter().filter(|s| **s < score + 3).count() > 1 {
            return None;
        }
        char::from_digit(digit as u32, 10)
    }
    // The PMC emblem is to the left of the level. Never read a partial
    // number at a crop edge or pick a winner among conflicting thresholds.
    pub(super) fn pmc_level(&self) -> Option<u32> {
        let a = self.region(565, 140, 96, 68, 1);
        let mut candidate = None;
        let mut votes = 0;
        for t in [105, 120, 130, 145, 155] {
            let columns = runs(a.w, |x| (0..a.h).any(|y| a.at(x, y) < t));
            if !(1..=2).contains(&columns.len()) {
                continue;
            }
            let mut n = 0;
            let mut valid = true;
            for (l, r) in columns {
                let rows = runs(a.h, |y| (l..r).any(|x| a.at(x, y) < t));
                let top = rows.first()?.0;
                let bottom = rows.last()?.1;
                if l == 0
                    || r == a.w
                    || !(14..=38).contains(&(r - l))
                    || !(40..=54).contains(&(bottom - top))
                {
                    valid = false;
                    break;
                }
                let Some(d) = a.classify(l, r, top, bottom, t, &digits::MASKS[10..]) else {
                    valid = false;
                    break;
                };
                n = n * 10 + d.to_digit(10)?;
                if n == 0 {
                    valid = false;
                    break;
                }
            }
            if valid {
                if candidate.is_some_and(|v| v != n) {
                    return None;
                }
                candidate = Some(n);
                votes += 1;
            }
        }
        candidate.filter(|_| votes >= 2)
    }
    pub(super) fn numbers(&self) -> (Option<u32>, Option<u32>) {
        let read = |x, y, w, h, timer| {
            let a = self.region(x, y, w, h, 1);
            let mut v = vec![];
            for t in [130, 145, 120, 155, 105] {
                if let Some(d) = a.digits(t, false, timer)
                    && !d.is_empty()
                {
                    if v.contains(&d) {
                        return Some(d);
                    }
                    v.push(d);
                }
            }
            None
        };
        let seconds = [835, 858, 866, 819, 880]
            .into_iter()
            .find_map(|x| read(x, 658, 122, 26, true))
            .filter(|s| s.len() == 6)
            .and_then(|s| {
                let n = s.parse::<u32>().ok()?;
                let (h, m, s) = (n / 10000, n / 100 % 100, n % 100);
                (h < 4 && m < 60 && s < 60).then_some(h * 3600 + m * 60 + s)
            });
        let xp = read(751, 726, 202, 41, false)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|v| *v <= 999999);
        (seconds, xp)
    }
}
fn kill_total(line: &str) -> Option<u32> {
    experience_count(line, false)
}
fn experience_count(line: &str, head: bool) -> Option<u32> {
    let s = line.to_lowercase();
    let i = s.find(['(', '['])?;
    let label = s[..i].trim();
    if head {
        if !matches!(
            label,
            "попадания в голову"
                | "попаданий в голову"
                | "headshots"
                | "head shots"
                | "hits to the head"
        ) {
            return None;
        }
    } else if ![
        "уничтожение противника",
        "уничтожение противников",
        "elimination of enemies",
        "elimination of the enemy",
        "enemy elimination",
        "enemy kills",
        "enemies killed",
        "elimination of enemy",
        "elimination of opponents",
    ]
    .contains(&label)
    {
        return None;
    }
    let end = s[i + 1..].find([')', ']'])?;
    // Windows OCR reads the square 8 as Cyrillic В even in a numeric field.
    let v = s[i + 1..i + 1 + end]
        .trim()
        .replace(['в', 'b'], "8")
        .replace('з', "3")
        .replace('б', "6")
        .parse::<u32>()
        .ok()?;
    (v <= 99).then_some(v)
}
fn experience_total(p: &Page, readers: &[OcrEngine]) -> [Option<u32>; 2] {
    let mut previous = [None; 2];
    let mut confirmed = [None; 2];
    for scale in [2, 3, 4] {
        let mut labels = p.region(445, 315, 515, 465, scale);
        for v in labels.gray.iter_mut() {
            *v = v.saturating_sub(125).saturating_mul(2);
        }
        for reader in readers {
            let lines = labels.lines(reader).unwrap_or_default();
            let hits = [
                lines.iter().find_map(|s| kill_total(s)),
                lines.iter().find_map(|s| experience_count(s, true)),
            ];
            if hits == [None, None] {
                continue;
            }
            for (i, n) in hits.into_iter().enumerate() {
                if n.is_some() {
                    if previous[i] == n {
                        confirmed[i] = n;
                    }
                    previous[i] = n;
                }
            }
            break;
        }
        if confirmed.iter().all(Option::is_some) {
            break;
        }
    }
    confirmed
}
use crate::combat::faction;
#[derive(Default)]
pub(super) struct Session {
    calibration: calibration::Calibration,
    pub omit_details: bool,
    pub confirmed: Confirm,
    details: std::collections::BTreeMap<u32, crate::combat::Kill>,
    rows: std::collections::BTreeMap<u32, String>,
    pub seen: bool,
    xp_kills: Option<u32>,
    xp_kills_conflict: bool,
    scroll: bool,
    bottom: Option<u32>,
    // Only keep strips for a local diagnostic contact sheet.
    strips: std::collections::BTreeMap<u32, Vec<u8>>,
    heading: Vec<u8>,
}
// Keep the original reading unless both independent resamplings agree.
// Substituting look-alike characters globally would corrupt legitimate names.
fn pmc_consensus(primary: &str, second: &str, third: &str) -> String {
    if second == third
        && second.len() == primary.len()
        && second
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        && primary.bytes().zip(second.bytes()).all(|(a, b)| {
            a == b
                || [b"1Il".as_slice(), b"8Be", b"O0", b"S5", b"Z2", b"1d"]
                    .iter()
                    .any(|set| set.contains(&a) && set.contains(&b))
        })
    {
        second.to_string()
    } else {
        primary.to_string()
    }
}

#[test]
fn ambiguous_pmc_names_need_agreement() {
    assert_eq!(pmc_consensus("A1e92", "Al892", "Al892"), "Al892");
    assert_eq!(pmc_consensus("A1e92", "Al892", "A1e92"), "A1e92");
    assert_eq!(pmc_consensus("A1e92", "Al894", "Al894"), "A1e92");
}
impl Session {
    fn table(&mut self, p: &Page, readers: &[OcrEngine]) {
        let extent = 600 + if p.w == 1512 { (p.h - 1080).max(0) } else { 0 };
        let nums = p.region(85, 246, 64, extent, 1);
        let threshold = nums
            .gray
            .iter()
            .min()
            .copied()
            .unwrap_or(0)
            .saturating_add(42)
            .clamp(100, 185);
        let mut ids = vec![];
        // The scroll thumb is beside the status column. Its position indicates
        // unseen rows, never an exact number of kills.
        let rail = p.region(1420, 246, 20, extent, 1);
        let thumb = runs(rail.h, |y| {
            (0..rail.w).filter(|x| rail.at(*x, y) < 128).count() >= 3
        })
        .into_iter()
        .find(|(top, bottom)| *bottom - *top >= 44);
        self.scroll |= thumb.is_some();
        let mut lowest = 0;
        for (top, bottom) in runs(nums.h, |y| (0..nums.w).any(|x| nums.at(x, y) < threshold)) {
            if !(14..=24).contains(&(bottom - top)) {
                continue;
            }
            lowest = (top + bottom) / 2;
            let row = p.region(85, 246 + top, 64, bottom - top, 1);
            if let Some(i) = row
                .digits(threshold, true, false)
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|n| (1..=99).contains(n))
            {
                ids.push((i, (top + bottom) / 2));
            }
        }
        if thumb.is_none()
            && !self.scroll
            && ids
                .first()
                .is_some_and(|(i, y)| *i == 2 && (85..=98).contains(y))
            && (18..45).any(|j| (0..nums.w).any(|x| nums.at(x, j) < threshold))
        {
            ids.insert(0, (1, ids[0].1 - 60));
        }
        // Infer only a missing index between two confirmed neighbours on the same grid.
        let mut gaps = vec![];
        for pair in ids.windows(2) {
            let [(a, y), (b, z)] = [pair[0], pair[1]];
            if b == a + 2
                && (z - y - 120).abs() <= 4
                && (y + 48..y + 73).any(|j| (0..nums.w).any(|x| nums.at(x, j) < threshold))
            {
                gaps.push((a + 1, (y + z) / 2));
            }
        }
        ids.extend(gaps);
        ids.sort_by_key(|r| r.1);
        if ids.is_empty()
            || ids.windows(2).any(|w| {
                w[1].0 <= w[0].0 || ((w[1].1 - w[0].1) - (w[1].0 - w[0].0) as i32 * 60).abs() > 6
            })
        {
            return;
        }
        if let Some((id, y)) = ids.last().copied()
            && y == lowest
            && y >= extent - 40
            && thumb.is_some_and(|(_, b)| b >= extent - 10)
        {
            self.bottom = Some(id);
        }
        let keep = cfg!(test) || trace::enabled() || windows::save_raid_screens();
        if keep && self.heading.is_empty() {
            self.heading = p.region(76, 190, 1340, 59, 1).gray;
        }
        let column = p.region(894, 246, 185, extent + 3, 2);
        let mut words = vec![];
        for reader in readers {
            let mut ws = column.words(reader).unwrap_or_default();
            ws.sort_by_key(|w| w.1);
            words.push(ws);
        }
        let columns = |x, w, contrast| {
            let mut strip = p.region(x, 246, w, extent + 3, 3);
            if contrast {
                for v in &mut strip.gray {
                    *v = v.saturating_sub(126).saturating_mul(2);
                }
            }
            readers
                .iter()
                .map(|r| {
                    let mut ws = strip.words(r).unwrap_or_default();
                    ws.sort_by_key(|w| w.1);
                    ws
                })
                .collect::<Vec<_>>()
        };
        let names = if self.omit_details {
            vec![]
        } else {
            columns(513, 275, true)
        };
        let statuses = columns(1084, 333, false);
        let strong = columns(1084, 333, true);
        for (id, y) in ids {
            let kind = words
                .iter()
                .find_map(|ws| {
                    let name = ws
                        .iter()
                        .filter(|w| (w.0 - 2 * y).abs() < 40)
                        .map(|w| w.2.as_str())
                        .collect::<String>();
                    faction(&name)
                })
                .or_else(|| {
                    for (k, contrast, dy) in [(3, 110, 0), (2, 150, -2), (4, 160, 1)] {
                        let mut crop = p.region(894, 246 + y - 20 + dy, 185, 40, k);
                        for v in &mut crop.gray {
                            *v = v.saturating_sub(contrast).saturating_mul(2);
                        }
                        for r in readers {
                            let raw = crop
                                .words(r)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|w| w.2)
                                .collect::<String>();
                            if let Some(f) = faction(&raw) {
                                return Some(f);
                            }
                        }
                    }
                    None
                })
                .unwrap_or("UNKNOWN");
            let row = |ws: &Vec<(i32, i32, String)>| {
                ws.iter()
                    .filter(|w| (w.0 - 3 * y).abs() < 60)
                    .map(|w| w.2.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let d = self
                .details
                .entry(id)
                .or_insert_with(|| crate::combat::Kill {
                    index: id,
                    ..Default::default()
                });
            if d.elapsed.is_none() {
                let mut seen = vec![];
                'phase: for phase in [0, 1, 6, 2, 5, 3, 4] {
                    let mut timer = p.region(380, 246 + y - 14, 127, 28, 1);
                    for (i, row) in timer.gray.chunks_mut(127).enumerate() {
                        row.rotate_right((i + phase) / 7);
                    }
                    for t in 100..=235 {
                        if let Some(n) = timer
                            .digits(t, false, true)
                            .and_then(|v| v.parse::<u32>().ok())
                        {
                            if seen.contains(&n) && n < 40000 && n % 100 < 60 && n / 100 % 100 < 60
                            {
                                d.elapsed = Some(n / 10000 * 3600 + n / 100 % 100 * 60 + n % 100);
                                break 'phase;
                            }
                            seen.push(n);
                        }
                    }
                }
            }
            if d.elapsed.is_none() {
                let timer = p.region(380, 246 + y - 18, 127, 36, 2);
                for r in readers {
                    let raw = timer
                        .words(r)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|w| w.2)
                        .collect::<String>()
                        .replace(['Ø', 'ø', 'О', 'O'], "0");
                    let digits = raw.chars().filter(char::is_ascii_digit).collect::<String>();
                    if digits.len() == 6
                        && raw.contains([':', '.', '•'])
                        && let Ok(n) = digits.parse::<u32>()
                        && n < 40000
                        && n % 100 < 60
                        && n / 100 % 100 < 60
                    {
                        d.elapsed = Some(n / 10000 * 3600 + n / 100 % 100 * 60 + n % 100);
                        break;
                    }
                }
            }
            // Read wrapped status rows in line order. The unit can sit on a second line.
            if !self.omit_details
                && d.distance.is_none()
                && statuses
                    .iter()
                    .any(|ws| ws.iter().any(|w| (w.0 - 3 * y).abs() < 67 && w.1 > 820))
            {
                let crop = p.region(1084, 246 + y - 27, 344, 54, 2);
                for r in readers {
                    let mut ws = crop.words(r).unwrap_or_default();
                    ws.sort_by_key(|w| (w.0 > 54, w.1));
                    let line = ws.into_iter().map(|w| w.2).collect::<Vec<_>>().join(" ");
                    let line = line.replace("Снайперская.", "Снайперская,");
                    d.status(&line, true);
                    if d.distance
                        .as_ref()
                        .is_some_and(|v| v.len() >= 2 && !v.contains('.'))
                    {
                        // Check the baseline for a decimal point before the final digit.
                        let tail = p.region(1365, 246 + y - 24, 49, 26, 1);
                        let min = *tail.gray.iter().min().unwrap_or(&255);
                        for t in min..=min.saturating_add(55).min(222) {
                            let ink = runs(tail.w, |x| (0..tail.h).any(|j| tail.at(x, j) < t));
                            if ink.len() < 3 {
                                continue;
                            }
                            let (l, r) = ink[ink.len() - 2];
                            if r - l <= 3
                                && ink.last().is_some_and(|(a, b)| b - a >= 6)
                                && (0..tail.h)
                                    .filter(|j| (l..r).any(|x| tail.at(x, *j) < t))
                                    .count()
                                    <= 3
                                && (14..24).any(|j| (l..r).any(|x| tail.at(x, j) < t))
                            {
                                if let Some(v) = &mut d.distance {
                                    v.insert(v.len() - 1, '.');
                                }
                                break;
                            }
                        }
                    }
                    if d.distance.is_some() {
                        break;
                    }
                }
            }
            for line in statuses.iter().chain(&strong).map(row) {
                d.status(&line, !self.omit_details);
            }
            if !self.omit_details
                && d.weapon
                    .as_deref()
                    .is_some_and(|v| v.contains(' ') && v.contains("Moc"))
                && let Some(reader) = readers.first()
            {
                let crop = p.region(1084, 246 + y - 23, 344, 46, 2);
                let mut ws = crop.words(reader).unwrap_or_default();
                ws.sort_by_key(|w| w.1);
                let line = ws
                    .into_iter()
                    .map(|w| w.2)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace("Снайперская.", "Снайперская,");
                let mut retry = crate::combat::Kill::default();
                retry.status(&line, true);
                if retry
                    .weapon
                    .as_ref()
                    .is_some_and(|w| w.starts_with("Мосина"))
                {
                    d.weapon = retry.weapon;
                }
            }
            if !self.omit_details
                && d.weapon
                    .as_ref()
                    .is_some_and(|s| s.starts_with("Moc") && s.contains(" "))
                && let Some(reader) = readers.first()
            {
                let a = p.region(1084, 246 + y - 23, 344, 46, 3);
                let text = a.lines(reader).unwrap_or_default().join(" ");
                if text.contains("Мосина Снайперская") {
                    d.weapon = Some("Мосина Снайперская".into());
                }
            }
            // A small decimal point is often dropped by Windows OCR.
            if let Some(distance) = &mut d.distance
                && distance.len() >= 2
                && !distance.contains('.')
            {
                let strip = p.region(1200, 246 + y - 14, 217, 28, 1);
                let t = strip
                    .gray
                    .iter()
                    .min()
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(38)
                    .clamp(110, 215);
                let ink = runs(strip.w, |x| (0..28).any(|j| strip.at(x, j) < t));
                if ink.len() >= 5 {
                    let (a, b) = ink[ink.len() - 4];
                    if b - a <= 4
                        && (0..28)
                            .filter(|j| (a..b).any(|x| strip.at(x, *j) < t))
                            .count()
                            <= 3
                        && (17..22).any(|j| (a..b).any(|x| strip.at(x, j) < t))
                    {
                        distance.insert(distance.len() - 1, '.');
                    }
                }
            }
            // Re-read a decimal range independently: the slashed zero often becomes a six.
            if let Some(raw) = d
                .distance
                .as_ref()
                .filter(|v| v.contains('6') && v.len() >= 3)
                && let Some(reader) = readers.last()
            {
                let retry = |scale| {
                    let mut line = p.region(1084, 246 + y - 18, 333, 36, scale);
                    for v in &mut line.gray {
                        *v = v.saturating_sub(110).saturating_mul(2);
                    }
                    line.words(reader)
                        .ok()?
                        .into_iter()
                        .map(|w| w.2.replace(',', "."))
                        .find(|v| {
                            let digits = raw.replace('.', "");
                            v.split_once('.').is_some_and(|(_, tail)| tail.len() == 1)
                                && v.len() == digits.len() + 1
                                && v != raw
                                && v.bytes()
                                    .filter(|b| *b != b'.')
                                    .zip(digits.bytes())
                                    .all(|(a, b)| a == b || (a == b'0' && b == b'6'))
                        })
                };
                if let Some(first) = retry(3)
                    && retry(4).as_ref() == Some(&first)
                {
                    d.distance = Some(first);
                }
            }
            let pmc = matches!(kind, "USEC" | "BEAR" | "PMC");
            if !self.omit_details && d.name.is_none() {
                let mut options = names
                    .iter()
                    .map(row)
                    .map(|s| s.replace(['—', '–'], "_"))
                    .collect::<Vec<_>>();
                if matches!(kind, "UNTAR" | "SCAV")
                    && let Some(reader) = if kind == "UNTAR" {
                        readers.last()
                    } else {
                        readers.first()
                    }
                {
                    let mut crop = p.region(513, 246 + y - 18, 275, 36, 3);
                    for v in &mut crop.gray {
                        *v = v.saturating_sub(110).saturating_mul(2);
                    }
                    let mut ws = crop.words(reader).unwrap_or_default();
                    ws.sort_by_key(|w| w.1);
                    let name = ws.into_iter().map(|w| w.2).collect::<Vec<_>>().join(" ");
                    if name.contains(' ') && name.chars().all(|c| c.is_alphabetic() || c == ' ') {
                        options.insert(0, name);
                    }
                }
                if pmc {
                    options.reverse();
                    let strip = p.region(513, 246 + y - 14, 275, 28, 1);
                    let t = strip
                        .gray
                        .iter()
                        .min()
                        .copied()
                        .unwrap_or(0)
                        .saturating_add(45)
                        .clamp(110, 200);
                    let low = (21..25)
                        .map(|j| {
                            runs(strip.w, |x| strip.at(x, j) < t)
                                .iter()
                                .filter(|(a, b)| {
                                    b - a >= 7
                                        && (*a..*b).filter(|x| strip.at(*x, j - 4) < t).count() < 4
                                })
                                .count()
                        })
                        .max()
                        .unwrap_or(0);
                    for v in &mut options {
                        if low > 0 && v.matches(['-', '_']).count() == low {
                            *v = v.replace('-', "_");
                        }
                    }
                }
                if !pmc && kind != "UNKNOWN" {
                    // Prefer the OCR language that agrees with the in-game faction.
                    options.sort_by_key(|name| !crate::combat::matches_faction(name, kind));
                }
                d.name = options.into_iter().find(|v| {
                    (2..=36).contains(&v.chars().count())
                        && v.chars().any(char::is_alphanumeric)
                        && v.chars().all(|c| c.is_alphanumeric() || " _-.".contains(c))
                        && (!pmc || v.is_ascii())
                });
                if pmc
                    && let Some(primary) = d.name.as_deref()
                    && primary.bytes().any(|b| b"1Il8BeO0S5Z2".contains(&b))
                    && let Some(reader) = readers.last()
                {
                    let retry = |scale, offset| {
                        let mut crop = p.region(513, 246 + y - 18, 275, 36, scale);
                        if offset > 0 {
                            for pixel in &mut crop.gray {
                                *pixel = pixel.saturating_sub(offset).saturating_mul(2);
                            }
                        }
                        let mut words = crop.words(reader).unwrap_or_default();
                        words.sort_by_key(|w| w.1);
                        words
                            .into_iter()
                            .map(|w| w.2)
                            .collect::<String>()
                            .replace(['—', '–'], "_")
                    };
                    let normalize = |v: String| {
                        if primary.contains('_')
                            && v.replace('-', "_").matches('_').count()
                                == primary.matches('_').count()
                        {
                            v.replace('-', "_")
                        } else {
                            v
                        }
                    };
                    let second = normalize(retry(3, 0));
                    if second.len() == primary.len() && second != primary {
                        d.name = Some(pmc_consensus(primary, &second, &normalize(retry(2, 110))));
                    }
                }
            }
            if keep && !self.strips.contains_key(&id) {
                self.strips
                    .insert(id, p.region(76, 246 + y - 30, 1340, 60, 1).gray);
            }
            let entry = self.rows.entry(id).or_default();
            if entry.is_empty() || entry == "UNKNOWN" {
                *entry = kind.to_owned();
            }
        }
    }
    pub fn strip_sheet(&mut self) -> Option<Page> {
        if self.strips.is_empty() {
            return None;
        }
        let mut gray = std::mem::take(&mut self.heading);
        for strip in std::mem::take(&mut self.strips).into_values() {
            gray.extend(strip);
        }
        Some(Page {
            w: 1340,
            h: (gray.len() / 1340) as i32,
            gray,
            source: (0, 0),
            offsets: Default::default(),
            badge: false,
        })
    }
    pub fn coverage(&self) -> (usize, bool, Option<u32>) {
        (self.rows.len(), self.scroll, self.bottom)
    }
    fn observe_experience_kills(&mut self, count: Option<u32>) {
        if self.xp_kills_conflict {
            return;
        }
        if matches!((self.xp_kills, count), (Some(0), Some(n)) | (Some(n), Some(0)) if n > 0) {
            self.xp_kills = None;
            self.xp_kills_conflict = true;
        } else {
            self.xp_kills = count.or(self.xp_kills);
        }
    }

    pub fn expected_rows(&self) -> Option<u32> {
        self.xp_kills
            .or(self.bottom)
            .or(self.confirmed.result.kills)
    }
    pub fn finish(&mut self) -> Stats {
        let mut s = std::mem::take(&mut self.confirmed.result);
        // A zero contradicted by a positive counter is not a confirmed zero.
        // Resolve only using independent complete rows, rather than picking
        // an arbitrary one of the conflicting counters.
        let mut xp_kills = self.xp_kills;
        if self.xp_kills_conflict
            || matches!((s.kills, xp_kills), (Some(0), Some(n)) | (Some(n), Some(0)) if n > 0)
        {
            s.kills = None;
            xp_kills = None;
        }
        // Positive XP awarded specifically for eliminations contradicts a zero.
        // General combat XP is not evidence that an enemy was killed.
        if s.xp_parts.get("eliminations").is_some_and(|n| *n > 0) {
            if s.kills == Some(0) {
                s.kills = None;
            }
            if xp_kills == Some(0) {
                xp_kills = None;
            }
        }
        // Sparse OCR rows still prove at least their greatest ordinal.
        let greatest_row = self.rows.keys().next_back().copied().unwrap_or(0);
        if s.kills.is_some_and(|n| n < greatest_row) {
            s.kills = None;
        }
        if !self.rows.is_empty() {
            // Join by the game's row number even if scrolling skipped intermediate rows.
            s.details = self
                .details
                .iter()
                .map(|(index, kill)| {
                    let mut d = kill.clone();
                    d.faction = self.rows.get(index).cloned();
                    d
                })
                .collect();
            s.victims = self.rows.values().cloned().collect();
            if s.kills.is_none()
                && self.rows.keys().copied().eq(1..=self.rows.len() as u32)
                && ((!self.scroll && self.rows.len() <= 99)
                    || self.bottom == Some(self.rows.len() as u32))
            {
                s.kills = Some(self.rows.len() as u32);
            }
        }
        if self.scroll
            && self.bottom.is_none()
            && s.kills.is_some_and(|n| n <= s.victims.len() as u32)
        {
            s.kills = None;
        }
        if let Some(k) = xp_kills
            && k >= s.victims.len() as u32
            && (!self.scroll || k > 10)
            && self.bottom.is_none_or(|v| v == k)
            && self.rows.keys().all(|i| *i <= k)
        {
            s.kills = Some(k);
        }
        s.match_killer();
        s.resolve_npcs();
        s
    }
}
impl Session {
    pub fn observe(&mut self, p: &Page, readers: &[OcrEngine]) -> &'static str {
        self.calibration.select(p.source);
        p.offsets.set([0; 3]);
        let mut needs_death = self.confirmed.result.fatal_hit.is_none()
            || (!self.omit_details && self.confirmed.result.killer.is_none());
        if p.badge && needs_death {
            death::read(p, readers, &mut self.confirmed.result, self.omit_details);
        }
        let mut best = Stats::default();
        let mut kind = "";
        let mut menu = false;
        for reader in readers {
            let Ok(markers) = p.words(reader) else {
                continue;
            };
            let mut lines = p.group_lines(markers.clone());
            let title = lines.join(" ").to_lowercase().replace('ё', "е");
            let has = |words: &[&str]| words.iter().any(|w| title.contains(w));
            let ended = has(&[
                "рейд окончен",
                "рейд завершен",
                "raid ended",
                "raid exit status",
            ]);
            let stats = has(&[
                "статистика рейда",
                "raid statistics",
                "пройдено",
                "distance traveled",
                "damage dealt to body",
                "урон нанесенный по телу",
                "ammo used",
                "боеприпасов израсходован",
                "израсходовано патронов",
                "попаданий",
                "hit count",
            ]);
            if has(&[
                "бонус к опыту",
                "получено опыта",
                "experience gained",
                "exp gained",
                "experience bonus",
                "опыт получено",
                "опыта получено",
                "exp received",
                "experience received",
            ]) && (ended || has(&["боевой опыт", "combat experience", "combat exp"]))
            {
                self.seen = true;
                let mut frame = Stats::default();
                frame.xp = self.confirmed.result.xp;
                let geometry = self.calibration.resolve(2, &markers);
                p.read_experience(readers, &mut frame, geometry.unwrap_or_default());
                if frame.xp_parts.len() >= 2 {
                    self.calibration.remember(2, geometry);
                }
                let out = &mut self.confirmed.result;
                out.xp = out.xp.or(frame.xp);
                if frame.progress.is_some()
                    && out.xp == frame.xp
                    && out.progress.as_ref().is_none_or(|old| {
                        frame.progress.as_ref().is_some_and(|new| {
                            old.level == new.level
                                && old.total == new.total
                                && old.remaining == new.remaining
                        })
                    })
                {
                    out.progress = frame.progress.take();
                }
                // A zero from a single OCR read is not confirmation. The
                // replicated experience_total path below verifies explicit zero.
                out.kills = out.kills.or(frame.kills.filter(|n| *n > 0));
                out.headshots = out.headshots.or(frame.headshots.filter(|n| *n > 0));
                let quality = |s: &Stats| {
                    let parts = &s.xp_parts;
                    let sum = ["eliminations", "headshots", "streak", "heavy_damage"]
                        .iter()
                        .filter_map(|k| parts.get(*k))
                        .sum::<u32>();
                    (parts.get("combat") == Some(&sum), parts.len())
                };
                let better = quality(&frame) > quality(out);
                for (key, n) in frame.xp_parts {
                    if better {
                        out.xp_parts.insert(key, n);
                    } else {
                        out.xp_parts.entry(key).or_insert(n);
                    }
                }
                if self.xp_kills.is_none() || self.confirmed.result.headshots.is_none() {
                    let [kills, headshots] = experience_total(p, readers);
                    self.observe_experience_kills(kills);
                    let heads = headshots.filter(|n| {
                        *n > 0 || self.confirmed.result.headshots.is_none_or(|old| old == 0)
                    });
                    self.confirmed.result.headshots = heads.or(self.confirmed.result.headshots);
                }
                return "end";
            }
            if self.seen
                && has(&["убежище", "hideout"])
                && has(&["торговля", "trading", "персонаж", "character"])
                && !ended
            {
                menu = true;
                continue;
            }
            if !ended
                && !(stats
                    && has(&["окончен", "raid ended"])
                    && has(&["здоровье", "добыча", "health", "loot", "бой", "combat"]))
            {
                continue;
            }
            self.seen = true;
            if !ended {
                lines.insert(0, "рейд окончен".into());
            }
            if has(&[
                "фракция",
                "faction",
                "список убийств",
                "kill list",
                "список убитых",
            ]) && has(&[
                "статус",
                "status",
                "убит",
                "в голову",
                "killed",
                "headshot",
                "location",
                "локация",
            ]) {
                let geometry = self.calibration.resolve(0, &markers);
                p.offsets.set(geometry.unwrap_or_default());
                self.table(p, readers);
                p.offsets.set([0; 3]);
                if self.rows.values().any(|k| k != "UNKNOWN") {
                    self.calibration.remember(0, geometry);
                }
                // Keep the original bilingual text fallback on non-standard layouts.
                if self.rows.is_empty() {
                    best = Stats::parse(&lines);
                }
                kind = "kills";
                break;
            }
            if stats {
                kind = "stats";
                // A second pass on an enlarged value column can verify a short-lived statistics screen.
                let mut parsed = Stats::parse(&lines);
                // Repeated Windows OCR can misread a slashed zero as 2 on every frame.
                parsed.damage = None;
                let geometry = self.calibration.resolve(1, &markers);
                p.offsets.set(geometry.unwrap_or_default());
                p.read_stats(&mut self.confirmed.result, markers, readers);
                p.offsets.set([0; 3]);
                if self.confirmed.result.damage.is_some() || self.confirmed.result.meters.is_some()
                {
                    self.calibration.remember(1, geometry);
                }
                if self.confirmed.result.meters.is_none() && title.contains("км пройдено")
                {
                    let values = p.region(1120, 160, 135, 745, 2);
                    for r in readers {
                        for (_, _, raw) in values.words(r).unwrap_or_default() {
                            let val = raw.replace(',', ".");
                            if let Some(m) = fixed(&val, 3).filter(|m| *m <= 100000)
                                && lines.iter().any(|l| {
                                    l.to_lowercase().contains("км пройдено")
                                        && l.replace(['.', ','], "").ends_with(&m.to_string())
                                })
                            {
                                self.confirmed.result.meters = Some(m);
                            }
                        }
                    }
                }
                if self.confirmed.result.meters.is_some() {
                    parsed.meters = None;
                }
                best = parsed;
                break;
            }
            let killed = has(&["убит в бою", "погиб в бою", "killed in action"]);
            if p.badge || killed || has(&["время рейда", "raid time", "выжил", "survived"])
            {
                if !p.badge && needs_death && killed {
                    death::read(p, readers, &mut self.confirmed.result, self.omit_details);
                    needs_death = false;
                }
                let (secs, xp) = p.numbers();
                if let Some(t) = secs {
                    self.confirmed.result.seconds.get_or_insert(t);
                }
                if let Some(x) = xp {
                    self.confirmed.result.xp.get_or_insert(x);
                }
                kind = "outcome";
            }
        }
        self.confirmed.observe(best);
        if menu && kind.is_empty() {
            "menu"
        } else {
            kind
        }
    }
}
#[cfg(test)]
fn load_frame(dir: &Path, file: &str) -> Page {
    let mut rd = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(dir.join(file)).unwrap(),
    ))
    .read_info()
    .unwrap();
    let mut gray = vec![0; rd.output_buffer_size().unwrap()];
    let info = rd.next_frame(&mut gray).unwrap();
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    Page {
        w: info.width as i32,
        h: info.height as i32,
        gray,
        source: (0, 0),
        offsets: Default::default(),
        badge: file.starts_with("outcome"),
    }
}
#[test]
#[ignore = "local post-raid crops"]
fn replay_pages() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    for id in ["1798402325047", "1798406758112"] {
        let mut session = Session::default();
        for n in [
            "outcome",
            "candidate-0",
            "candidate-1",
            "candidate-2",
            "candidate-3",
            "candidate-4",
            "candidate-5",
        ] {
            let p = load_frame(&root, &format!("{n}-{id}.png"));
            let kind = session.observe(&p, &readers);
            println!("{n} {kind} {:?} {:?}", p.numbers(), session.coverage());
            if n == "candidate-1" && id.ends_with("112") {
                assert_eq!(
                    {
                        let old = session.confirmed.result.clone();
                        let result = session.finish().kills;
                        session.confirmed.result = old;
                        result
                    },
                    None
                );
            }
            if kind == "end" && id.ends_with("047") {
                let mut skipped = Session::default();
                assert_eq!(skipped.observe(&p, &readers), "end");
                let only_xp = skipped.finish();
                assert_eq!(only_xp.kills, Some(8));
                assert!(only_xp.victims.is_empty());
                println!(
                    "XP page alone: {:?} kills, no invented factions",
                    only_xp.kills
                );
            }
            let _ = kind;
        }
        println!("experience_total={:?}", session.xp_kills);
        if let Some(path) = std::env::var_os("EFT_STRIP_DIR") {
            let page = session.strip_sheet().unwrap();
            let file =
                fs::File::create(PathBuf::from(path).join(format!("list-{id}.png"))).unwrap();
            page.write_png(file).unwrap();
        }
        let stats = session.finish();
        assert_eq!((stats.shots, stats.hits), (None, None));
        if id == "1798402325047" {
            assert_eq!(
                stats.victims,
                [
                    "BEAR", "SCAV", "SCAV", "SCAV", "SCAV", "SCAV", "SCAV", "SCAV"
                ]
            );
            assert_eq!(
                (
                    stats.kills,
                    stats.seconds,
                    stats.xp,
                    stats.damage,
                    stats.meters
                ),
                (Some(8), Some(1793), Some(7415), Some(395), Some(4779))
            );
        } else {
            assert_eq!(stats.details[8].npc_id.as_deref(), Some("boss/partisan"));
            assert_eq!(
                stats.victims,
                [
                    "BEAR", "BEAR", "UNTAR", "SCAV", "UNTAR", "UNTAR", "SCAV", "SCAV", "BOSS",
                    "BEAR", "BEAR", "SCAV", "SNIPER"
                ]
            );
            assert_eq!(
                (
                    stats.kills,
                    stats.seconds,
                    stats.xp,
                    stats.damage,
                    stats.meters
                ),
                (Some(13), Some(2018), Some(28896), None, None)
            );
        }
        println!("{id} {}", serde_json::to_string(&stats).unwrap());
    }
}

#[test]
fn unknown_event_and_partial_list() {
    let mut s = Session::default();
    s.rows.insert(1, "UNKNOWN".into());
    s.rows.insert(2, "BLACK_DIVISION".into());
    let v = s.finish();
    assert_eq!(v.kills, Some(2));
    assert_eq!(v.victims, ["UNKNOWN", "BLACK_DIVISION"]);
    let mut partial = Session::default();
    partial.rows.insert(4, "BOSS".into());
    assert_eq!(partial.finish().kills, None);
}

#[test]
fn xp_without_scrolling() {
    assert_eq!(kill_total("Уничтожение противника [В) 1372"), Some(8));
    assert_eq!(kill_total("Enemy kills (13) 3500"), Some(13));
    assert_eq!(kill_total("Enemy kills (0) 0"), Some(0));
    assert_eq!(kill_total("Уничтожение противника (0) 0"), Some(0));
    assert_eq!(experience_count("Headshots (0) 0", true), Some(0));
    assert_eq!(kill_total("Enemy kills () 0"), None);
    assert_eq!(kill_total("Enemy kills (O) 0"), None);
    assert_eq!(kill_total("Попадания в голову (7)"), None);
    assert_eq!(kill_total("Уничтожение противника 1372"), None);
    let mut s = Session {
        scroll: true,
        xp_kills: Some(13),
        ..Default::default()
    };
    for n in 1..=10 {
        s.rows.insert(n, "SCAV".into());
    }
    let v = s.finish();
    assert_eq!(v.kills, Some(13));
    assert_eq!(v.victims.len(), 10);
}

#[test]
fn confirmed_zero_requires_evidence_and_never_overrides_rows() {
    assert_eq!(Session::default().finish().kills, None);
    let mut zero = Session {
        xp_kills: Some(0),
        ..Default::default()
    };
    assert_eq!(zero.finish().kills, Some(0));
    let mut contradictory = Session {
        xp_kills: Some(0),
        ..Default::default()
    };
    contradictory.confirmed.result.kills = Some(0);
    contradictory.rows.insert(1, "SCAV".into());
    assert_eq!(contradictory.finish().kills, Some(1));
    for (a, b) in [(0, 3), (3, 0)] {
        let mut conflict = Session {
            xp_kills: Some(b),
            ..Default::default()
        };
        conflict.confirmed.result.kills = Some(a);
        assert_eq!(conflict.finish().kills, None);
    }
    let mut conflict = Session::default();
    conflict.observe_experience_kills(Some(3));
    conflict.observe_experience_kills(Some(0));
    conflict.observe_experience_kills(Some(0));
    assert_eq!(conflict.finish().kills, None);
    let mut awarded = Session {
        xp_kills: Some(0),
        ..Default::default()
    };
    awarded
        .confirmed
        .result
        .xp_parts
        .insert("eliminations".into(), 300);
    assert_eq!(awarded.finish().kills, None);
    let mut combat_only = Session {
        xp_kills: Some(0),
        ..Default::default()
    };
    combat_only
        .confirmed
        .result
        .xp_parts
        .insert("combat".into(), 100);
    assert_eq!(combat_only.finish().kills, Some(0));
    let mut sparse = Session::default();
    sparse.confirmed.result.kills = Some(1);
    sparse.rows.insert(3, "SCAV".into());
    assert_eq!(sparse.finish().kills, None);
}

#[test]
#[ignore = "requires a local post-raid experience page and Windows OCR"]
fn replay_experience_only() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    let readers = engines();
    let file = PathBuf::from(std::env::var_os("EFT_EXPERIENCE_PAGE").unwrap());
    let p = load_frame(
        file.parent().unwrap(),
        file.file_name().unwrap().to_str().unwrap(),
    );
    let mut session = Session::default();
    let page = session.observe(&p, &readers);
    println!(
        "page={page} count={:?} visible_rows={}",
        session.xp_kills,
        session.rows.len()
    );
    for k in [2, 3, 4] {
        let mut labels = p.region(445, 315, 515, 465, k);
        for v in &mut labels.gray {
            *v = v.saturating_sub(125).saturating_mul(2);
        }
        for r in &readers {
            for line in labels.lines(r).unwrap_or_default() {
                if line.to_lowercase().contains("противник") || kill_total(&line).is_some()
                {
                    println!("scale={k} label={line} parsed={:?}", kill_total(&line));
                }
            }
        }
    }
    drop(readers);
    unsafe { winrt::Win32::System::WinRT::RoUninitialize() };
    assert_eq!(page, "end");
    let result = session.finish();
    assert!(result.victims.is_empty());
    assert_eq!(
        result.kills,
        Some(
            std::env::var("EFT_EXPECTED_KILLS")
                .unwrap()
                .parse()
                .unwrap()
        )
    );
}

// Read a right-aligned statistic independently of Windows' word recognition.
// Require agreement at two contrast levels and reject touching or ambiguous digits.
impl Page {
    fn small_number(&self, y: i32) -> Option<String> {
        let a = self.region(1140, y - 15, 105, 30, 1);
        let lo = *a.gray.iter().min()? as i32;
        let hi = *a.gray.iter().max()? as i32;
        if hi - lo < 45 {
            return None;
        }
        let mut votes = std::collections::BTreeMap::new();
        for pct in [38, 42, 46, 50, 54, 58, 62] {
            let t = (lo + (hi - lo) * pct / 100) as u8;
            if let Some(n) = a.read_small(t) {
                *votes.entry(n).or_insert(0) += 1;
            }
        }
        let mut valid = votes.into_iter().filter(|(_, count)| *count >= 2);
        let (v, _) = valid.next()?;
        valid.next().is_none().then_some(v)
    }
    fn read_small(&self, t: u8) -> Option<String> {
        let mut out = String::new();
        let mut end = 0;
        for (l, r) in runs(self.w, |x| (0..self.h).any(|y| self.at(x, y) < t)) {
            let rows = runs(self.h, |y| (l..r).any(|x| self.at(x, y) < t));
            let top = rows.first()?.0;
            let bottom = rows.last()?.1;
            if !out.is_empty() && l - end > 6 {
                return None;
            }
            end = r;
            if r - l <= 3 && bottom - top <= 4 && top >= 16 && !out.is_empty() && !out.contains('.')
            {
                out.push('.');
                continue;
            }
            if !(11..=15).contains(&(bottom - top)) || !(4..=11).contains(&(r - l)) {
                return None;
            }
            out.push(self.classify(l, r, top, bottom, t, digits::SMALL)?);
        }
        (end >= 94 && !out.ends_with('.')).then_some(out)
    }
    fn read_stats(&self, s: &mut Stats, mut words: Vec<(i32, i32, String)>, readers: &[OcrEngine]) {
        let mut rows: Vec<(i32, Vec<(i32, String)>)> = vec![];
        let singles: Vec<_> = words
            .iter()
            .filter(|(_, x, w)| {
                *x > 1210 && *x < 1245 && w.len() == 1 && w.as_bytes()[0].is_ascii_digit()
            })
            .map(|(y, _, w)| (*y, w.clone()))
            .collect();
        words.sort();
        for (y, x, word) in words {
            let y = y * 907 / self.scale_height();
            if x * 1512 / self.w >= 1100 || y < 165 {
                continue;
            }
            if rows.last().is_none_or(|(last, _)| y - last > 10) {
                rows.push((y, vec![]));
            }
            rows.last_mut().unwrap().1.push((x, word));
        }
        for (y, mut row) in rows {
            row.sort();
            let label = row
                .into_iter()
                .map(|(_, word)| word)
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
                .replace('ё', "е");
            let value = self.small_number(y);
            // Never interpret the fractional tail of a distance or accuracy as an integer.
            if label.contains("общая точность")
                || label.contains("overall accuracy")
                || label == "accuracy"
            {
                if let Some(bp) = value
                    .as_deref()
                    .and_then(|v| match v {
                        "0" => Some(0),
                        "1" => Some(10000),
                        _ => fixed(v, 4),
                    })
                    .filter(|v| *v <= 10000)
                {
                    s.accuracy_bp = Some(bp);
                }
                continue;
            }
            let decimal = label.contains("здоровья восстановлено")
                || label.contains("health restored")
                || label.contains("км пройдено")
                || label.contains("distance traveled");
            let Some(value) = value.or_else(|| {
                if decimal {
                    return None;
                }
                if label.contains("боеприпасов израсходован")
                    && let Some((_, one)) = singles.iter().find(|(j, _)| (j - y).abs() < 9)
                {
                    return Some(one.clone());
                }
                self.number_range(1140, y - 15, 105, 30, 11, 16)
                    .or_else(|| {
                        if label.contains("боеприпас")
                            || label.contains("ammo used")
                            || label.contains("патронов")
                        {
                            self.numeric_retry(readers, 1140, y - 15, 105, 30)
                        } else {
                            None
                        }
                    })
                    .map(|v| v.to_string())
            }) else {
                continue;
            };
            if label.contains("здоровья восстановлено") || label.contains("health restored")
            {
                if let Some(v) = fixed(&value, 2) {
                    s.health_centi = Some(v);
                }
                continue;
            }
            if label.contains("км пройдено")
                || label.contains("distance traveled") && label.contains("km")
            {
                if let Some(v) = fixed(&value, 3).filter(|n| *n <= 100000) {
                    s.meters = Some(v);
                }
                continue;
            }
            let Ok(n) = value.parse::<u32>() else {
                continue;
            };
            if n > 100000 {
                continue;
            }
            let has = |words: &[&str]| words.iter().any(|w| label.contains(w));
            if let Some((key, _, _)) = crate::combat::EXTRA_STATS.iter().find(|(_, ru, en)| {
                has(&[&ru.to_lowercase().replace('ё', "е"), &en.to_lowercase()])
            }) {
                s.extra_stats.entry((*key).into()).or_insert(n);
                continue;
            }
            let slot = if has(&["убийств в голову", "headshot kills"]) && n <= 99 {
                &mut s.headshots
            } else if has(&[
                "урон нанесенный по телу",
                "урон по телу",
                "damage dealt to body",
                "damage dealt to the body",
            ]) {
                &mut s.damage
            } else if has(&[
                "урон поглощенный броней",
                "урон поглощённый бронёй",
                "damage absorbed by armor",
                "damage absorbed by armour",
                "damage dealt to armor",
            ]) {
                &mut s.armor_damage
            } else if has(&["смертельных попаданий", "fatal hits", "lethal hits"]) && n <= 1000
            {
                &mut s.fatal_hits
            } else if has(&["переломов", "fractures"]) {
                &mut s.fractures
            } else if has(&["тел обыскано", "bodies looted", "bodies searched"]) {
                &mut s.bodies
            } else if has(&[
                "сейфов взломано",
                "safes unlocked",
                "safes cracked",
                "safes opened",
            ]) {
                &mut s.safes
            } else if has(&["оружия найдено", "weapons found"])
                && !has(&["метательного", "throwing", "throwable", "melee"])
            {
                &mut s.weapons
            } else if has(&[
                "найдено обвесов",
                "обвесов найдено",
                "mods found",
                "attachments found",
            ]) {
                &mut s.mods
            } else if has(&["снаряжения найдено", "equipment found", "gear found"])
            {
                &mut s.gear
            } else if has(&[
                "боеприпасов израсходован",
                "израсходовано патронов",
                "ammo used",
                "shots fired",
            ]) {
                &mut s.shots
            } else if matches!(
                label.trim(),
                "количество попаданий"
                    | "попаданий"
                    | "число попаданий"
                    | "hit count"
                    | "hits"
            ) {
                &mut s.hits
            } else {
                continue;
            };
            *slot = Some(n);
        }
    }
}
fn fixed(raw: &str, places: usize) -> Option<u32> {
    let (whole, frac) = raw.split_once('.')?;
    if frac.len() > places || frac.is_empty() {
        return None;
    }
    format!("{whole}{frac:0<places$}").parse().ok()
}
#[test]
#[ignore = "local full game frames and OCR crops"]
fn replay_measurements() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from("../work/review-2045");
    let mut s = Session::default();
    for name in ["stats", "end"] {
        let p = load_frame(&root, &format!("{name}-1798479930394.png"));
        println!(
            "{} {:?}",
            s.observe(&p, &readers),
            p.lines(&readers[0])
                .unwrap()
                .into_iter()
                .filter(|l| l.contains("голову") || l.contains("телу"))
                .collect::<Vec<_>>()
        );
    }
    let r = s.finish();
    println!("new_json {}", serde_json::to_string(&r).unwrap());
    assert_eq!(
        [
            r.damage,
            r.headshots,
            r.health_centi,
            r.fractures,
            r.bodies,
            r.safes,
            r.weapons,
            r.mods,
            r.gear,
            r.meters
        ],
        [780, 8, 9714, 2, 11, 1, 2, 36, 81, 4278].map(Some)
    );
    let mut s = Session::default();
    let old = PathBuf::from("../work/review-1228");
    for n in [4, 5] {
        let p = load_frame(&old, &format!("candidate-{n}-1798402325047.png"));
        s.observe(&p, &readers);
    }
    let old = s.finish();
    println!("old_json {}", serde_json::to_string(&old).unwrap());
    assert_eq!(
        [
            old.damage,
            old.headshots,
            old.health_centi,
            old.bodies,
            old.weapons,
            old.mods,
            old.gear,
            old.meters
        ],
        [395, 7, 3432, 5, 1, 20, 28, 4779].map(Some)
    );
    for ms in [11617, 11708, 11963] {
        let p = raw(&root, ms);
        let mut s = Session::default();
        s.observe(&p, &readers);
        assert_eq!(s.finish().damage, Some(780), "frame {ms}");
    }
}
#[cfg(test)]
fn raw(root: &Path, ms: u32) -> Page {
    let f = fs::File::open(root.join(format!("frame-{ms:07}.png"))).unwrap();
    let mut rd = png::Decoder::new(std::io::BufReader::new(f))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; rd.output_buffer_size().unwrap()];
    let info = rd.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let gray = pixels
        .chunks_exact(1920 * 3)
        .take(907)
        .flat_map(|row| {
            row[204 * 3..1716 * 3]
                .chunks_exact(3)
                .map(|p| 255 - p[0].max(p[1]).max(p[2]))
        })
        .collect();
    Page {
        gray,
        w: 1512,
        h: 907,
        source: (0, 0),
        offsets: Default::default(),
        badge: ms == 5963,
    }
}
#[test]
#[ignore = "compare diagnostic intervals on a local timing session"]
fn compare_intervals() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from("../work/review-2045");
    let timeline = fs::read_to_string(root.join("frames.csv")).unwrap();
    let mut frames = vec![];
    for line in timeline.lines().skip(1) {
        let cols = line.split(',').collect::<Vec<_>>();
        if cols[6] != "queued" {
            continue;
        }
        let ms = cols[0].parse::<u32>().unwrap();
        let bytes = fs::metadata(root.join(format!("frame-{ms:07}.png")))
            .unwrap()
            .len();
        frames.push((
            ms,
            cols[4].parse::<usize>().unwrap(),
            cols[5] == "true",
            bytes,
            raw(&root, ms),
        ));
    }
    let mut baseline = None;
    for gap in [0, 150, 200, 250, 300, 400] {
        let mut s = Session::default();
        let mut last = None;
        let mut size = 0;
        let mut selected = vec![];
        for &(ms, bright, badge, bytes, ref p) in &frames {
            if gap != 0 && !trace::select_full(last, ms.into(), bright, badge, gap) {
                continue;
            }
            last = Some(ms.into());
            size += bytes;
            selected.push(ms);
            s.observe(p, &readers);
        }
        let stats = s.finish();
        if gap == 0 {
            baseline = Some(stats.clone());
        }
        if gap == 150 {
            assert_eq!(Some(&stats), baseline.as_ref());
            assert_eq!(stats.victims.len(), 11);
            assert_eq!(stats.headshots, Some(8));
            assert!(selected.contains(&5963));
        }
        println!(
            "gap={gap} count={} bytes={size} chosen={selected:?} {stats:?}",
            selected.len()
        );
    }
}

#[test]
#[ignore = "local kill table"]
fn replay_details() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let mut session = Session::default();
    assert_eq!(
        session.observe(&load_frame(&root, "kills-1798494355812.png"), &readers),
        "kills"
    );
    let p = load_frame(&root, "outcome-1798486181929.png");
    session.observe(&p, &readers);
    let s = session.finish();
    assert!(
        s.details
            .iter()
            .all(|k| k.weapon.as_deref() == Some("HK 417A2")),
        "{:?}",
        s.details
    );
    assert_eq!(s.fatal_hit.as_deref(), Some("eyes"));
    assert_eq!(
        s.details
            .iter()
            .filter_map(|k| k.distance.as_deref())
            .collect::<Vec<_>>(),
        ["4", "7.9", "45.3", "11.4", "35.7"]
    );
    let mut basic = Session {
        omit_details: true,
        ..Default::default()
    };
    basic.observe(&load_frame(&root, "kills-1798494355812.png"), &readers);
    let limited = basic.finish();
    assert_eq!(limited.victims, s.victims);
    assert_eq!(limited.details.len(), s.details.len());
    for (a, b) in limited.details.iter().zip(&s.details) {
        assert!(a.name.is_none() && a.weapon.is_none() && a.distance.is_none());
        assert_eq!((a.elapsed, &a.hit), (b.elapsed, &b.hit));
    }
    // Check OCR punctuation without embedding player names in the repository.
    assert_eq!(
        s.details
            .iter()
            .take(2)
            .filter_map(|k| k.name.as_deref())
            .map(|s| (s.len(), s.matches('_').count()))
            .collect::<Vec<_>>(),
        [(12, 1), (8, 2)]
    );
    assert_eq!(
        s.details
            .iter()
            .filter_map(|k| k.elapsed)
            .collect::<Vec<_>>(),
        [164, 500, 622, 914, 919]
    );
}

mod experience;

#[test]
#[ignore = "local captured pages; report field coverage without player names"]
fn replay_local_fields() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let id = "1798494355812";
    let mut session = Session::default();
    for n in ["outcome", "kills", "stats", "end"] {
        let p = load_frame(&root, &format!("{n}-{id}.png"));
        println!("{} {:?} {:?}", n, p.numbers(), p.pmc_level());
        for _ in 0..2 {
            session.observe(&p, &readers);
        }
    }
    let stats = session.finish();
    assert_eq!(
        (stats.shots, stats.hits, stats.damage),
        (Some(42), Some(18), Some(548))
    );
    assert_eq!(
        (stats.kills, stats.headshots, stats.xp),
        (Some(5), Some(3), Some(7865))
    );
    assert_eq!(stats.details.len(), 5);
    assert_eq!(
        stats
            .details
            .iter()
            .filter(|d| d.hit.as_deref() == Some("head"))
            .count(),
        3
    );
}

#[test]
#[ignore = "uses the local screenshot setting and saved example pages with an isolated LOCALAPPDATA"]
fn local_page_storage_replay() {
    let out = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    assert!(out.ends_with("raid-capture-qa"));
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let end = Utc::now();
    let mut collector = Collector::start(end, Instant::now());
    for name in ["outcome", "kills", "stats", "end"] {
        let page = load_frame(&root, &format!("{name}-1798494355812.png"));
        assert!(
            collector
                .tx
                .as_ref()
                .unwrap()
                .send((Instant::now(), page))
                .is_ok()
        );
    }
    drop(collector.tx.take());
    let stats = collector.worker.join().unwrap();
    assert_eq!(stats.kills, Some(5));
    for name in ["outcome", "kills", "stats", "end", "list"] {
        let file = format!("{name}-{}.png", end.timestamp_millis());
        let img = load_frame(&out.join("TarkovStatsApp/Autoscreen"), &file);
        assert!(img.w > 0 && img.h > 0);
    }
}
#[test]
#[ignore = "uses the local screenshot setting and saved example pages with an isolated LOCALAPPDATA"]
fn rapid_menu_replay() {
    let out = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    assert!(out.ends_with("raid-capture-qa"));
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let end = Utc::now() - chrono::Duration::days(1);
    let mut collector = Collector::start(end, Instant::now());
    for name in ["outcome", "kills", "stats", "end"] {
        let page = load_frame(&root, &format!("{name}-1798564550900.png"));
        if name == "end" {
            let mut blank = load_frame(&root, "stats-1798564550900.png");
            blank.gray.fill(245);
            assert!(
                collector
                    .tx
                    .as_ref()
                    .unwrap()
                    .send((Instant::now(), blank))
                    .is_ok()
            );
        }
        assert!(
            collector
                .tx
                .as_ref()
                .unwrap()
                .send((Instant::now(), page))
                .is_ok()
        );
    }
    drop(collector.tx.take());
    let stats = collector.worker.join().unwrap();

    assert_eq!(
        (stats.kills, stats.shots, stats.hits, stats.damage),
        (Some(3), Some(96), Some(13), Some(345))
    );
    assert_eq!(
        (stats.armor_damage, stats.fatal_hits, stats.accuracy_bp),
        (Some(226), Some(3), Some(900))
    );
    assert!(stats.details[0].name.as_ref().unwrap().starts_with('d'));
    assert_eq!(stats.details[0].distance.as_deref(), Some("60.1"));
    let dir = out.join("TarkovStatsApp/Autoscreen");
    assert!(
        !dir.join(format!("end-{}.png", end.timestamp_millis()))
            .exists()
    );
    assert!(std::fs::read_dir(dir).unwrap().flatten().any(|e| {
        let file = e.file_name().to_string_lossy().into_owned();
        file.starts_with("unknown-") && file.ends_with(&format!("-{}.png", end.timestamp_millis()))
    }));
}

#[test]
#[ignore = "local post-raid pages"]
fn replay_lighthouse_reserve_factory() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    for id in ["1798569812852", "1798570493600", "1798567286822"] {
        let mut session = Session::default();
        for name in ["outcome", "kills", "stats", "end", "end-repeat"] {
            let file = format!("{name}-{id}.png");
            if !root.join(&file).exists() {
                continue;
            }
            let p = load_frame(&root, &file);
            session.observe(&p, &readers);
        }
        let s = session.finish();
        match id {
            "1798569812852" => {
                assert_eq!(s.details.len(), 9);
                assert_eq!(s.details[0].elapsed, Some(415));
                assert_eq!(s.details[3].distance.as_deref(), Some("52.6"));
                assert_eq!(s.details[4].distance.as_deref(), Some("45.4"));
                for k in &s.details[3..6] {
                    assert_eq!(k.weapon.as_deref(), Some("Мосина Снайперская"));
                }
                assert_eq!(
                    (s.xp_parts["headshots"], s.headshots, s.damage),
                    (1446, Some(7), Some(1060))
                );
                assert_eq!(s.progress.unwrap().total, 1125662);
            }
            "1798570493600" => {
                assert_eq!(s.victims, ["SCAV", "GUARD"]);
                assert_eq!(s.fatal_hit.as_deref(), Some("nape"));
                assert_eq!(s.killer.as_deref(), Some("Салобон"));
                assert_eq!(s.killer_type.as_deref(), Some("GUARD"));
                assert!(s.killer_matched);
                assert_eq!(s.killer_id.as_deref(), Some("guard/glukhar"));
                assert_eq!(s.details[1].npc_id, s.killer_id);
                let p = s.progress.unwrap();
                assert_eq!((p.level, p.total, p.remaining), (28, 1248083, 95660));
            }
            _ => assert_eq!(s.xp_parts["looting"], 1015),
        }
    }
}

#[test]
#[ignore = "uses the local Factory and Reserve pages with a simulated tall window"]
fn replay_tall() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let mut session = Session::default();
    let p = load_frame(&root, "end-repeat-1798567286822.png");
    // Make space for a longer table between the top bar and the footer.
    let mut tall = p.region(0, 0, 1512, 1080, 1);
    tall.gray[907 * 1512..].fill(255);
    tall.gray
        .splice(600 * 1512..600 * 1512, std::iter::repeat_n(255, 360 * 1512));
    tall.h = 1440;
    tall.source = (1440, 1440);
    session.observe(&tall, &readers);
    let s = session.finish();
    assert_eq!(s.xp_parts["looting"], 1015);
    assert_eq!(s.xp, Some(12677));
}

#[cfg(test)]
fn simulate_frame(p: &Page, width: i32, height: i32) -> Page {
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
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
        let old = SelectObject(dc, bmp);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (width * height) as usize);
        let scale = 1080. / height as f64;
        for y in 0..height {
            let sy = ((y as f64 + 0.5) * scale - 0.5).max(0.);
            let iy = sy as i32;
            for x in 0..width {
                let sx = ((x - width / 2) as f64 + 0.5) * scale + 755.5;
                let ix = sx as i32;
                let v = if sx >= 0. && ix + 1 < p.w && iy + 1 < p.h {
                    let lerp = |j| {
                        p.at(ix, j) as f64 * (1. - sx.fract()) + p.at(ix + 1, j) as f64 * sx.fract()
                    };
                    (lerp(iy) * (1. - sy.fract()) + lerp(iy + 1) * sy.fract()).round() as u32
                } else {
                    255
                };
                pixels[(y * width + x) as usize] = (255 - v) * 0x010101;
            }
        }
        let result = Page::copy(
            dc,
            RECT {
                right: width,
                bottom: height,
                ..Default::default()
            },
        )
        .unwrap();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        result
    }
}
#[test]
#[ignore = "local Reserve fixture using memory DC"]
fn replay_sizes() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let mut failures = vec![];
    for (width, height) in [
        (1920, 1080),
        (1440, 1080),
        (1920, 1200),
        (2560, 1440),
        (3440, 1440),
        (1280, 720),
    ] {
        let mut session = Session::default();
        for name in ["kills", "stats", "end"] {
            let p = simulate_frame(
                &load_frame(&root, &format!("{name}-1798570493600.png")),
                width,
                height,
            );
            session.observe(&p, &readers);
        }
        let s = session.finish();
        if s.victims != ["SCAV", "GUARD"]
            || s.kills != Some(2)
            || s.shots != Some(7)
            || s.hits != Some(2)
            || s.damage != Some(70)
            || s.xp != Some(387)
            || s.progress.as_ref().map(|p| (p.level, p.total, p.remaining))
                != Some((28, 1248083, 95660))
        {
            failures.push((width, height));
        }
        println!(
            "SIZE {width} {height} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            s.victims, s.kills, s.shots, s.hits, s.damage, s.xp, s.progress
        );
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn sparse_rows_keep_identity_and_partial_status() {
    let mut session = Session::default();
    session.rows.insert(1, "SCAV".into());
    session.rows.insert(3, "GUARD".into());
    session.details.insert(
        3,
        crate::combat::Kill {
            index: 3,
            ..Default::default()
        },
    );
    session.xp_kills = Some(3);
    let expected = session.expected_rows();
    let mut stats = session.finish();
    stats.shots = Some(0);
    stats.record_capture([false, true, true, true], 2, expected);
    assert_eq!(stats.details[0].faction.as_deref(), Some("GUARD"));
    let c = stats.capture.unwrap();
    assert_eq!(c.expected, Some(3));
    assert_eq!(c.pages, [0, 2, 2, 1]);
    assert_eq!(c.unclassified, 2);
}

#[test]
#[ignore = "read-only replay from local logs and diagnostic crops"]
fn replay_transition_binding() {
    let time = std::env::var("EFT_END_MS").unwrap();
    let end = chrono::DateTime::from_timestamp_millis(time.parse().unwrap()).unwrap();
    let raids =
        crate::logs::scan(std::path::Path::new(&std::env::var_os("EFT_LOGS").unwrap())).unwrap();
    let raid = crate::outcomes::matching_raid(&raids, end).expect("one matching raid");
    assert_eq!(raid.map, "labyrinth");
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let readers = engines();
    let root = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let mut session = Session::default();
    for kind in ["outcome", "kills", "stats", "end", "end-repeat"] {
        let file = format!("{kind}-{time}.png");
        if root.join(&file).exists() {
            session.observe(&load_frame(&root, &file), &readers);
        }
    }
    let s = session.finish();
    println!(
        "map={} mode={:?} rows={} kills={:?} shots={:?} hits={:?} damage={:?} xp={:?}",
        raid.map,
        raid.metrics.mode,
        s.details.len(),
        s.kills,
        s.shots,
        s.hits,
        s.damage,
        s.xp
    );
    assert!(!s.details.is_empty());
}
