use super::*;
impl Page {
    fn region(&self, x: i32, y: i32, w: i32, h: i32, k: i32) -> Self {
        let mut gray = Vec::with_capacity((w * h * k * k) as usize);
        for j in 0..h * k {
            let sy = ((y * k + j) * self.h / (907 * k)).clamp(0, self.h - 1);
            for i in 0..w * k {
                let sx = ((x * k + i) * self.w / (1512 * k)).clamp(0, self.w - 1);
                gray.push(self.gray[(sy * self.w + sx) as usize]);
            }
        }
        Page {
            gray,
            w: w * k,
            h: h * k,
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
    (v > 0 && v <= 99).then_some(v)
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
    pub omit_details: bool,
    pub confirmed: Confirm,
    details: std::collections::BTreeMap<u32, crate::combat::Kill>,
    rows: std::collections::BTreeMap<u32, String>,
    pub seen: bool,
    xp_kills: Option<u32>,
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
        let nums = p.region(85, 246, 64, 600, 1);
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
        let rail = p.region(1420, 246, 20, 600, 1);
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
        if ids.is_empty()
            || ids.windows(2).any(|w| {
                w[1].0 <= w[0].0 || ((w[1].1 - w[0].1) - (w[1].0 - w[0].0) as i32 * 60).abs() > 6
            })
        {
            return;
        }
        if let Some((id, y)) = ids.last().copied()
            && y == lowest
            && y >= 560
            && thumb.is_some_and(|(_, b)| b >= 590)
        {
            self.bottom = Some(id);
        }
        let keep = cfg!(test) || trace::enabled() || windows::save_raid_screens();
        if keep && self.heading.is_empty() {
            self.heading = p.region(76, 190, 1340, 59, 1).gray;
        }
        let column = p.region(894, 246, 185, 603, 2);
        let mut words = vec![];
        for reader in readers {
            let mut ws = column.words(reader).unwrap_or_default();
            ws.sort_by_key(|w| w.1);
            words.push(ws);
        }
        let columns = |x, w, contrast| {
            let mut strip = p.region(x, 246, w, 603, 3);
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
            for line in statuses.iter().chain(&strong).map(row) {
                d.status(&line, !self.omit_details);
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
            badge: false,
        })
    }
    pub fn coverage(&self) -> (usize, bool, Option<u32>) {
        (self.rows.len(), self.scroll, self.bottom)
    }
    pub fn finish(&mut self) -> Stats {
        let mut s = std::mem::take(&mut self.confirmed.result);
        if !self.rows.is_empty() {
            s.details = self.details.values().cloned().collect();
            s.victims = self.rows.values().cloned().collect();
            if s.kills.is_none()
                && self.rows.keys().copied().eq(1..=self.rows.len() as u32)
                && ((!self.scroll && self.rows.len() <= 10)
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
        if let Some(k) = self.xp_kills
            && k >= s.victims.len() as u32
            && (!self.scroll || k > 10)
            && self.bottom.is_none_or(|v| v == k)
            && self.rows.keys().all(|i| *i <= k)
        {
            s.kills = Some(k);
        }
        s
    }
}
impl Session {
    pub fn observe(&mut self, p: &Page, readers: &[OcrEngine]) -> &'static str {
        if p.badge && self.confirmed.result.fatal_hit.is_none() {
            let strip = p.region(500, 566, 910, 39, 2);
            for reader in readers {
                let mut words = strip.words(reader).unwrap_or_default();
                words.sort_by_key(|w| w.1);
                let line = words.into_iter().map(|w| w.2).collect::<Vec<_>>().join(" ");
                if let Some((_, zone)) = line.rsplit_once('(')
                    && let Some(part) = crate::combat::body_part(zone)
                {
                    self.confirmed.result.fatal_hit = Some(part.to_owned());
                    break;
                }
            }
        }
        let mut best = Stats::default();
        let mut kind = "";
        let mut menu = false;
        for reader in readers {
            let Ok(mut lines) = p.lines(reader) else {
                continue;
            };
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
                "боеприпасов израсходовано",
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
                p.read_experience(readers, &mut self.confirmed.result);
                if self.xp_kills.is_none() || self.confirmed.result.headshots.is_none() {
                    let [kills, headshots] = experience_total(p, readers);
                    self.xp_kills = kills.or(self.xp_kills);
                    self.confirmed.result.headshots = headshots.or(self.confirmed.result.headshots);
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
                self.table(p, readers);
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
                p.read_stats(reader, &mut self.confirmed.result);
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
            if p.badge
                || has(&[
                    "время рейда",
                    "raid time",
                    "выжил",
                    "survived",
                    "убит в бою",
                    "killed in action",
                ])
            {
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
    fn read_stats(&self, reader: &OcrEngine, s: &mut Stats) {
        let mut rows: Vec<(i32, Vec<(i32, String)>)> = vec![];
        let mut words = self.words(reader).unwrap_or_default();
        words.sort();
        for (y, x, word) in words {
            let y = y * 907 / self.h;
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
                self.number_range(1140, y - 15, 105, 30, 11, 16)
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
            let slot = if has(&[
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
                "боеприпасов израсходовано",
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
    let end = Utc::now();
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
