use super::*;

// The target icon separates the attacker (left) from the local character
// (right). Its vertical position changes with the post-raid screen layout.
fn target(p: &Page) -> Option<(i32, i32, u8)> {
    let band = p.region(120, 535, 1272, 95, 1);
    for threshold in [190, 215, 150] {
        let spans = runs(band.w, |x| (0..band.h).any(|y| band.at(x, y) < threshold));
        for (i, &(l, r)) in spans.iter().enumerate() {
            if !(19..=25).contains(&(r - l))
                || i == 0
                || i + 1 == spans.len()
                || l - spans[i - 1].1 < 10
                || spans[i + 1].0 - r < 9
            {
                continue;
            }
            let rows = runs(band.h, |y| (l..r).any(|x| band.at(x, y) < threshold));
            let [(t, b)] = rows.as_slice() else { continue };
            if !(19..=25).contains(&(b - t)) {
                continue;
            }
            let x = (l + r) / 2;
            let y = (t + b) / 2;
            let ink = |dx: i32, dy: i32| band.at(x + dx, y + dy) < threshold;
            // Ring, crosshairs, central head and clear areas beside it.
            if [(-8, 0), (8, 0), (0, -8), (0, 8), (0, -3), (0, 2)]
                .into_iter()
                .filter(|&(a, b)| ink(a, b))
                .count()
                >= 5
                && !ink(-5, -3)
                && !ink(5, -3)
                && !ink(-8, -8)
                && !ink(8, 8)
            {
                return Some((120 + x, 535 + y, threshold));
            }
        }
    }
    None
}

fn valid_name(s: &str) -> bool {
    (2..=36).contains(&s.chars().count())
        && s.chars().any(char::is_alphanumeric)
        && s.chars()
            .all(|c| c.is_alphanumeric() || " _-.'".contains(c))
}

pub(super) fn read(p: &Page, readers: &[OcrEngine], stats: &mut Stats, omit_details: bool) {
    let marker = target(p);
    let (x, y, t) = marker.unwrap_or((720, 587, 190));
    // Find the isolated account emblem immediately before the name. OCR
    // sometimes reads it as digits (e.g. "17") or as part of the nickname.
    let before = p.region(x - 520, y - 12, 520, 24, 1);
    let spans = runs(520, |i| (0..24).any(|j| before.at(i, j) < t));
    let name_start = (0..spans.len().saturating_sub(1))
        .rev()
        .find_map(|i| {
            let (mut l, r) = spans[i];
            let next = spans[i + 1].0;
            // A thin gap can split the edition emblem into two components.
            if i > 0 && l - spans[i - 1].1 <= 2 && r - spans[i - 1].0 <= 26 {
                l = spans[i - 1].0;
            }
            if !(18..=26).contains(&(r - l)) || next - r < 7 || next >= 500 {
                return None;
            }
            let rows = runs(24, |j| (l..r).any(|i| before.at(i, j) < t));
            (rows.last()?.1 - rows.first()?.0 >= 19).then_some(x - 520 + next - 3)
        })
        .unwrap_or(x - 510);
    let top = (y - 35).clamp(532, 552);
    let strip = p.region(120, top, 1272, 73, 2);
    let mut candidates = Vec::new();
    for reader in readers {
        let mut words = strip.words(reader).unwrap_or_default();
        words.sort_by_key(|w| w.1);
        let right = words
            .iter()
            .filter(|w| w.1 > 2 * (x - 120 + 12))
            .map(|w| w.2.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some((_, zone)) = right.rsplit_once(['(', '['])
            && let Some(part) = crate::combat::body_part(zone)
        {
            stats.fatal_hit.get_or_insert_with(|| part.to_owned());
        }
        if marker.is_none() || omit_details || stats.killer.is_some() {
            continue;
        }
        let mut pieces = Vec::new();
        for (cy, cx, w) in words.iter().rev() {
            let left = 120 + cx / 2;
            if left >= x - 15 || (top + cy / 2 - y).abs() > 12 {
                continue;
            }
            if left < name_start || !valid_name(w) {
                break;
            }
            if let Some((next, _)) = pieces.last()
                && next - left > w.chars().count() as i32 * 17 + 14
            {
                break;
            }
            pieces.push((left, w.as_str()));
        }
        pieces.reverse();
        if let Some(&(left, _)) = pieces.first() {
            let name = pieces.iter().map(|w| w.1).collect::<Vec<_>>().join(" ");
            if valid_name(&name) {
                candidates.push((name, left));
            }
        }
    }
    if candidates.is_empty() {
        return;
    }
    // A report triangle is distinct from the ordinary silhouette in front
    // of an NPC name. Never infer a PMC solely from a Latin nickname.
    let reported = spans.into_iter().any(|(l, r)| {
        if !(12..=16).contains(&(r - l)) || x - 520 + r > candidates[0].1 - 4 {
            return false;
        }
        let rows = runs(24, |j| (l..r).any(|i| before.at(i, j) < t));
        let [(a, b)] = rows.as_slice() else {
            return false;
        };
        let count = |j| (l..r).filter(|&i| before.at(i, j) < t).count();
        (11..=16).contains(&(b - a)) && count(a + 2) > 9 && count(b - 2) < 8
    });
    let best = candidates.into_iter().max_by_key(|(name, _)| {
        if !reported && crate::combat::npc_type(name).is_some() {
            4
        } else if reported && name.is_ascii() {
            3
        } else if !name.is_ascii() && name.chars().all(|c| !c.is_ascii_alphabetic()) {
            2
        } else if name.is_ascii() {
            1
        } else {
            0
        }
    });
    if let Some((name, _)) = best {
        stats.killer_reportable = reported;
        stats.killer_type = crate::combat::infer_killer(&name, reported).map(str::to_owned);
        stats.killer = Some(name);
    }
}
#[test]
#[ignore = "local results, Windows OCR"]
fn replay_deaths() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let dir = PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
    let readers = engines();
    for file in [
        "outcome-1798570493600.png",
        "outcome-1798486181929.png",
        "outcome-1798569812852.png",
    ] {
        let p = super::load_frame(&dir, file);
        let mut result = Stats::default();
        read(&p, &readers, &mut result, false);
        match file {
            "outcome-1798570493600.png" => {
                assert_eq!(result.killer.as_deref(), Some("Салобон"));
                assert_eq!(result.killer_type.as_deref(), Some("GUARD"));
                assert_eq!(result.fatal_hit.as_deref(), Some("nape"));
                let mut private = Stats::default();
                read(&p, &readers, &mut private, true);
                assert!(private.killer.is_none() && private.killer_type.is_none());
                assert_eq!(private.fatal_hit, result.fatal_hit);
            }
            "outcome-1798486181929.png" => {
                assert_eq!(result.killer.as_ref().map(String::len), Some(7));
                assert_eq!(result.killer_type.as_deref(), Some("PMC"));
                assert_eq!(result.fatal_hit.as_deref(), Some("eyes"));
            }
            _ => assert!(result.killer.is_none() && result.fatal_hit.is_none()),
        }
    }
}
