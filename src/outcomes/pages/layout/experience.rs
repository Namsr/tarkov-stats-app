use super::*;
struct Restore<'a>(&'a std::cell::Cell<[i32; 3]>);
impl Drop for Restore<'_> {
    fn drop(&mut self) {
        self.0.set([0; 3]);
    }
}
use crate::combat::Progress;

fn votes(mut read: impl FnMut(u8) -> Option<u32>) -> Option<u32> {
    let mut matches = std::collections::BTreeMap::new();
    for t in [115, 125, 135, 145, 155, 165, 175, 185, 195] {
        if let Some(n) = read(t) {
            *matches.entry(n).or_insert(0) += 1;
        }
    }
    let (&n, &score) = matches.iter().max_by_key(|(_, v)| *v)?;
    (score >= 2 && matches.values().filter(|v| **v == score).count() == 1).then_some(n)
}

impl Page {
    // Read a contiguous group of digits going left from its right edge.
    fn right_number(&self, t: u8, lo: i32, hi: i32) -> Option<u32> {
        let mut digits = String::new();
        let mut edge = self.w;
        let mut groups = Vec::new();
        for (l, r) in runs(self.w, |x| (0..self.h).any(|y| self.at(x, y) < t))
            .into_iter()
            .rev()
        {
            let rows = runs(self.h, |y| (l..r).any(|x| self.at(x, y) < t));
            let (top, bottom) = (rows.first()?.0, rows.last()?.1);
            let h = bottom - top;
            if !(lo..=hi).contains(&h)
                || r - l > hi
                || r - l < 4
                || (!digits.is_empty() && edge - r > hi * 2 / 3)
            {
                break;
            }
            if !digits.is_empty() && hi <= 16 && edge - r >= 5 {
                groups.push(digits.len());
            }
            if hi <= 16 && (r - l > 10 || h < 11) {
                return None;
            }
            let masks = if hi <= 16 {
                digits::SMALL
            } else {
                &digits::MASKS[10..]
            };
            let digit = self.classify(l, r, top, bottom, t, masks).or_else(|| {
                if hi == 16 || hi == 20 {
                    self.classify(
                        l,
                        r,
                        top,
                        bottom,
                        t,
                        if hi == 16 { XP_SMALL } else { XP_MEDIUM },
                    )
                } else {
                    None
                }
            })?;
            digits.insert(0, digit);
            edge = l;
        }
        if hi <= 16 && groups.iter().any(|n| *n != 3) {
            return None;
        }
        digits.parse().ok()
    }
    pub(super) fn number_range(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        lo: i32,
        hi: i32,
    ) -> Option<u32> {
        let mut a = self.region(x, y, w, h, 1);
        if hi <= 16 {
            let min = *a.gray.iter().min()?;
            if min > 195 {
                return None;
            }
            if min > 115 {
                for pixel in &mut a.gray {
                    *pixel = ((*pixel as i32 - min as i32) * 145 / (230 - min as i32) + 85)
                        .clamp(0, 255) as u8;
                }
            }
        }
        // At low contrast the narrow left stems in small 1 and 6 disappear.
        votes(|t| {
            if hi <= 16 && t < 145 {
                None
            } else {
                a.right_number(t, lo, hi)
            }
        })
        .or_else(|| {
            if hi <= 16 {
                votes(|t| a.right_number(t, lo, hi))
            } else {
                None
            }
        })
    }
    fn base_xp(&self) -> Option<u32> {
        let mut formula = self.region(665, 799 + (self.h - 1080).max(0), 380, 34, 1);
        for v in &mut formula.gray {
            *v = 255 - *v;
        }
        votes(|t| {
            let cut = t / 2;
            let spans = runs(formula.w, |x| {
                (0..formula.h).any(|y| formula.at(x, y) < cut)
            });
            let mut out = String::new();
            for (l, r) in spans {
                let ys = runs(formula.h, |y| (l..r).any(|x| formula.at(x, y) < cut));
                let (top, bottom) = (ys.first()?.0, ys.last()?.1);
                if (6..=13).contains(&(bottom - top)) && top < 16 && (6..=14).contains(&(r - l)) {
                    return out.parse().ok();
                }
                if !(15..=21).contains(&(bottom - top))
                    || !(5..=15).contains(&(r - l))
                    || out.len() >= 6
                {
                    return None;
                }
                out.push(
                    formula
                        .classify(l, r, top, bottom, cut, &digits::MASKS[10..])
                        .or_else(|| formula.classify(l, r, top, bottom, cut, XP_MEDIUM))?,
                );
            }
            None
        })
    }
    fn gained(&self) -> Option<u32> {
        let bottom = self.region(630, 853 + (self.h - 1080).max(0), 260, 47, 1);
        votes(|t| bottom.right_number(t, 23, 29)).filter(|n| *n <= 999999)
    }
    pub(super) fn numeric_retry(
        &self,
        readers: &[OcrEngine],
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> Option<u32> {
        let mut votes = std::collections::BTreeMap::new();
        for k in [2, 3] {
            let mut crop = self.region(x, y, w, h, k);
            for v in &mut crop.gray {
                *v = v.saturating_sub(132).saturating_mul(2);
            }
            for reader in readers {
                let mut words = crop.words(reader).ok()?;
                words.sort_by_key(|v| v.1);
                let text = words
                    .into_iter()
                    .map(|v| v.2)
                    .collect::<String>()
                    .replace(['Ø', 'ø', 'О', 'O'], "0")
                    .replace(' ', "");
                if let Ok(n) = text.parse::<u32>() {
                    let hits = votes.entry(n).or_insert(0);
                    *hits += 1;
                    if *hits >= 2 {
                        return Some(n);
                    }
                }
            }
        }
        None
    }
    fn progress(&self, gain: u32, readers: &[OcrEngine]) -> Option<Progress> {
        let level = self
            .number_range(33, 183, 94, 77, 40, 52)
            .or_else(|| self.numeric_retry(readers, 33, 183, 94, 77))
            .filter(|n| (1..=99).contains(n))?;
        let total = self
            .number_range(201, 226, 250, 29, 16, 20)
            .or_else(|| self.numeric_retry(readers, 201, 226, 250, 29))?;
        let remaining = self
            .number_range(1090, 226, 245, 29, 16, 20)
            .or_else(|| self.numeric_retry(readers, 1090, 226, 245, 29))?;
        let top = self.region(60, 149, 1340, 31, 1);
        let tag = runs(top.w, |x| (0..top.h).any(|y| top.at(x, y) < 150))
            .into_iter()
            .find(|(l, r)| (30..=41).contains(&(r - l)))?
            .0;
        let shown = self
            .number_range(60 + tag - 118, 149, 116, 31, 16, 20)
            .or_else(|| self.numeric_retry(readers, 60 + tag - 118, 149, 116, 31))?;
        let arrows = self.region(134, 181, 1204, 16, 1);
        let (l, r) = runs(arrows.w, |x| (0..arrows.h).any(|y| arrows.at(x, y) < 150))
            .into_iter()
            .find(|(l, r)| (12..=21).contains(&(r - l)))?;
        let x = (l + r) / 2 + 134;
        progress(level, total, remaining, gain, shown, x)
    }
    pub(super) fn read_experience(&self, readers: &[OcrEngine], s: &mut Stats, geometry: [i32; 3]) {
        if let Some(xp) = self
            .gained()
            .or_else(|| self.numeric_retry(readers, 730, 852 + (self.h - 1080).max(0), 158, 50))
        {
            s.xp = Some(xp);
        }
        if let Some(progress) = s.xp.and_then(|xp| self.progress(xp, readers)) {
            s.progress = Some(progress);
        }
        // The base award precedes the first multiplication sign in the footer.
        if let Some(base) = self.base_xp() {
            s.xp_parts.insert("base".into(), base);
        }
        let _restore = Restore(&self.offsets);
        self.offsets.set(geometry);
        let mut combat_rows = std::collections::BTreeMap::new();
        let mut area = self.region(
            415,
            307,
            565,
            478 + if self.w == 1512 {
                (self.h - 1080).max(0)
            } else {
                0
            },
            2,
        );
        for v in &mut area.gray {
            *v = v.saturating_sub(125).saturating_mul(2);
        }
        for reader in readers {
            let mut words = area.words(reader).unwrap_or_default();
            words.sort();
            let mut rows: Vec<(i32, Vec<(i32, String)>)> = vec![];
            for (y, x, word) in words {
                let y = 307 + y / 2;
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
                if label.contains("бонус к опыту")
                    || label.contains("experience bonus")
                    || label.contains("xp bonus")
                {
                    if let Some(b) = self
                        .number_range(1020, y - 12, 19, 25, 11, 16)
                        .filter(|v| *v <= 100)
                    {
                        s.xp_parts.insert("bonus_pct".into(), b);
                    }
                }
                let Some(key) = xp_field(&label) else {
                    continue;
                };
                if matches!(key, "headshots" | "eliminations") {
                    let head = key == "headshots";
                    let slot = if head { &mut s.headshots } else { &mut s.kills };
                    if let Some(count) = experience_count(&label, head) {
                        slot.get_or_insert(count);
                    }
                }
                combat_rows.insert(key, y);
                if let Some(value) = self
                    .number_range(944, y - 13, 110, 27, 11, 16)
                    .filter(|v| *v <= 999999)
                {
                    s.xp_parts.entry(key.to_string()).or_insert(value);
                }
            }
        }
        // A truncated suffix is only recoverable if all four labels are visible,
        // the subtotal reconciles, and the actual ink spans the missing leading digits.
        let keys = ["eliminations", "headshots", "streak", "heavy_damage"];
        if let Some(&total) = s.xp_parts.get("combat")
            && keys
                .iter()
                .all(|k| combat_rows.contains_key(k) && s.xp_parts.contains_key(*k))
        {
            let sum = keys.iter().map(|k| s.xp_parts[*k]).sum::<u32>();
            if sum != total {
                let mut corrections = vec![];
                for key in keys {
                    let old = s.xp_parts[key];
                    let Some(expected) = total.checked_sub(sum - old) else {
                        continue;
                    };
                    let y = combat_rows[key];
                    if self.numeric_retry(readers, 944, y - 13, 110, 27) == Some(expected) {
                        corrections.push((key, expected));
                        continue;
                    }
                    if expected < 1000
                        || expected > 9999
                        || old >= 1000
                        || !expected.to_string().ends_with(&old.to_string())
                    {
                        continue;
                    }
                    let a = self.region(944, y - 13, 110, 27, 1);
                    let t = a
                        .gray
                        .iter()
                        .min()
                        .copied()
                        .unwrap_or(255)
                        .saturating_add(12);
                    let ink = runs(a.w, |x| (0..a.h).any(|j| a.at(x, j) < t));
                    if ink.len() == 4
                        && ink[0].0 < 70
                        && ink[3].1 > 102
                        && ink[1].0 - ink[0].1 >= 5
                        && ink.iter().all(|(l, r)| (4..=11).contains(&(r - l)))
                    {
                        corrections.push((key, expected));
                    }
                }
                if let [(key, n)] = corrections.as_slice() {
                    s.xp_parts.insert((*key).into(), *n);
                }
            }
        }
    }
}

// The first XP frame may still be counting up. The marker and remaining
// XP refer to the displayed increment, while the footer is already final.
fn progress(
    level: u32,
    total: u32,
    remaining: u32,
    gain: u32,
    shown: u32,
    x: i32,
) -> Option<Progress> {
    let delta = gain.checked_sub(shown)?;
    if remaining <= delta || total < shown || !(141..1329).contains(&x) {
        return None;
    }
    let ratio = f64::from(x - 141) / 1188.;
    let span = f64::from(remaining) / (1. - ratio);
    let before = ratio - f64::from(shown) / span;
    if before < -0.003 {
        return None;
    }
    let after = ratio + f64::from(delta) / span;
    Some(Progress {
        level,
        total: total.checked_add(delta)?,
        remaining: remaining - delta,
        before_bp: (10000. * before.max(0.)).round() as u32,
        after_bp: (10000. * after).round() as u32,
    })
}
fn xp_field(label: &str) -> Option<&'static str> {
    let keys: &[(&str, &[&str])] = &[
        (
            "combat",
            &["боевой опыт", "combat experience", "combat exp"],
        ),
        (
            "eliminations",
            &[
                "уничтожение противник",
                "elimination of",
                "enemy kills",
                "enemies killed",
            ],
        ),
        (
            "headshots",
            &["в голову", "headshot", "head shot", "hits to the head"],
        ),
        (
            "streak",
            &[
                "серию убийств",
                "kill streak",
                "killstreak",
                "consecutive kills",
            ],
        ),
        (
            "heavy_damage",
            &["тяжелый урон", "heavy damage", "severe damage"],
        ),
        (
            "exploration",
            &[
                "исследовательский опыт",
                "exploration experience",
                "exploration exp",
            ],
        ),
        (
            "exit",
            &[
                "за выход",
                "extraction",
                "exit the location",
                "leaving the location",
            ],
        ),
        (
            "healing",
            &["лечение и уход", "healing and", "treatment and"],
        ),
        ("treatment", &["лечение", "healing", "treatment"]),
        ("food", &["употребление еды", "eating", "food consumption"]),
        (
            "drink",
            &[
                "употребление напитков",
                "употребление воды",
                "drinking",
                "drink consumption",
            ],
        ),
        (
            "looting",
            &[
                "опыт за нахождение предметов",
                "опыт за добычу",
                "опыт за лут",
                "looting experience",
                "looting exp",
            ],
        ),
        (
            "discovery",
            &["бонус за исследование локации", "location discovery bonus"],
        ),
        ("search", &["обыск", "searching"]),
        (
            "items",
            &[
                "подбор предмет",
                "предметов подобрано",
                "items picked",
                "picking up",
            ],
        ),
    ];
    keys.iter()
        .find(|(_, patterns)| patterns.iter().any(|v| label.contains(v)))
        .map(|(key, _)| *key)
}

#[test]
fn animation_is_not_the_final_xp() {
    let p = progress(23, 678215, 62935, 7865, 387, 448).unwrap();
    assert_eq!((p.total, p.remaining), (685693, 55457));
    assert!(p.after_bp > p.before_bp);
    assert!(progress(23, 678215, 100, 7865, 387, 448).is_none());
}
#[test]
#[ignore = "local XP frames"]
fn xp_frames() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    let readers = engines();
    let dir = PathBuf::from(std::env::var_os("EFT_XP_DIR").unwrap());
    for name in std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("end-"))
    {
        let p = load_frame(&dir, &name);
        if (500..1000).filter(|x| p.at(*x, 30) < 100).count() < 20 {
            continue;
        }
        let mut s = Stats::default();
        p.read_experience(&readers, &mut s, [0; 3]);
        let counts = experience_total(&p, &readers);
        println!(
            "XP {name} {:?} {:?} {:?} {:?}",
            s.xp, s.progress, s.xp_parts, counts
        );
        if name == "end-1798494355812.png" {
            assert_eq!(s.xp, Some(7865));
            assert_eq!(counts, [Some(5), Some(3)]);
            assert_eq!(s.xp_parts["combat"], 2782);
            assert_eq!(s.xp_parts["headshots"], 962);
            assert_eq!(s.xp_parts["food"], 13);
            assert_eq!(s.progress.as_ref().unwrap().remaining, 55457);
        }
    }
}

// XP-specific normalized glyph masks for the two smaller numeric fonts.
const XP_SMALL: &[(u32, u128)] = &[
    (0, 0x668385818981819181a1433e),
    (0, 0x7ec3858d89818191b1a1c37e),
    (1, 0x38f8181818181818181818ff),
    (2, 0x3c7e030303030c183040c0ff),
    (2, 0x3cfe010101010c0830e0c0ff),
    (2, 0x3cff010101010e1870c080ff),
    (2, 0x7e01010101020c00304080ff),
    (2, 0xc301000001030408204080ff),
    (2, 0xfe0101010102041820c080ff),
    (2, 0xfe03010103060c1030c080ff),
    (3, 0x03020408303e0101010101fe),
    (3, 0x03020c18203e0201010103fe),
    (3, 0x7fff060c08100301010103fe),
    (3, 0xff060c08101e0301010103fe),
    (4, 0x040c1830202040c0ff000000),
    (4, 0x060e0a0212224282ff020202),
    (5, 0x8080808080fe0101010101fe),
    (5, 0xff80808080fe0101010101fe),
    (5, 0xffff808080800301010103fe),
    (6, 0x1c7fc0c0c0c0c3c1c1c1433e),
    (6, 0x7f40c0c0c0fec1414141433e),
    (6, 0x7f80000000fe01010101817e),
    (7, 0xfeff0306060c080010101010),
    (7, 0xff0101020204080810101010),
    (7, 0xffff010102060c0810101010),
    (8, 0x2c7ec38181c342818181c37e),
    (8, 0x3c7ec3c3c3c3e7838383c37e),
    (8, 0x7e838181c27e42818181c27e),
    (8, 0x7ec3c3c3c37ee7c3c1c1c37e),
    (9, 0x3c7ec38181817f01010103fe),
    (9, 0x3c7ec3c1c1c17f3f010103fe),
    (9, 0x7ec1818181417f010101037e),
];
const XP_MEDIUM: &[(u32, u128)] = &[
    (0, 0x7e03878581899191a1e1c17e),
    (0, 0x7ec3878789899991a1e1e17e),
    (1, 0x1878e808080808080808087f),
    (1, 0x1878f858181818181818187f),
    (1, 0x1c7cfc5c1c1c1c1c1c1c1c7f),
    (1, 0x38f8981818181818181818ff),
    (2, 0x7e01010101030c1860c080ff),
    (2, 0x7e03010103020c1c7040c0ff),
    (2, 0xfe83010101030e1860e0c0ff),
    (2, 0xfe83010103060c1860c080ff),
    (3, 0xff02060c103e01010101017e),
    (3, 0xff060408103c0200010002fe),
    (3, 0xff06060c383e0301010103fe),
    (4, 0x02060e0a32224242ff020202),
    (5, 0xff80808080fe01010101017e),
    (5, 0xff80808080fe0303030303fe),
    (5, 0xffc0c0c0c0fe03010101037e),
    (6, 0x7e40c0c0c0fec3c1c1c1c37e),
    (6, 0x7f80808080fe81818181817e),
    (7, 0xff0101020604080818101010),
    (7, 0xff01030306060c1818181818),
    (8, 0x7e418181014242818181817e),
    (8, 0x7e818181814341818181817e),
    (8, 0x7e828181804242818181817e),
    (8, 0x7e828181825ec2818181837e),
    (8, 0x7ec3818183fec6838181837e),
    (8, 0x7ec38181c17e43818181c17e),
    (8, 0x7ec38181c37eff8181c37f04),
    (8, 0x7ec38181c37fffc18181c37e),
    (9, 0x7e41818181817f3f0101017e),
    (9, 0x7e81818181817f0d010101fe),
];
