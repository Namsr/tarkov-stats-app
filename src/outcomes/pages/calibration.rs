//! Only geometry is persisted. Never store text, images or per-raid identifiers here.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
static GENERATION: AtomicU64 = AtomicU64::new(0);
static FILE_LOCK: Mutex<()> = Mutex::new(());
type Profiles = BTreeMap<String, [i32; 3]>;
fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("TarkovStatsApp/ocr-layout-v1.json"))
}
fn read() -> Profiles {
    path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default()
}
pub(crate) fn reset() -> bool {
    let Ok(_lock) = FILE_LOCK.lock() else {
        return false;
    };
    let Some(path) = path() else { return false };
    let cleared = match fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    if cleared {
        GENERATION.fetch_add(1, Ordering::Release);
    }
    cleared
}
#[derive(Default)]
pub(super) struct Calibration {
    generation: u64,
    source: (i32, i32),
    cache: Profiles,
    learned: [bool; 3],
}
impl Calibration {
    pub(super) fn select(&mut self, source: (i32, i32)) {
        let generation = GENERATION.load(Ordering::Acquire);
        if source == self.source && self.generation == generation {
            return;
        }
        self.generation = generation;
        self.source = source;
        self.learned = [false; 3];
        if source != (0, 0)
            && let Ok(_lock) = FILE_LOCK.lock()
        {
            self.cache = read();
        }
    }
    fn key(&self, kind: usize) -> String {
        format!("{}x{}-{kind}", self.source.0, self.source.1)
    }
    pub(super) fn resolve(&self, kind: usize, markers: &[(i32, i32, String)]) -> Option<[i32; 3]> {
        // Match several independent column headers. A single word may validate
        // a known profile, but cannot train a new one.
        let mut offsets = vec![];
        let mut vertical = vec![];
        let mut name = vec![];
        for (y, x, s) in markers {
            let word = s.to_lowercase().replace('ё', "е");
            let expected = match kind {
                0 if (185..=250).contains(y) => match word.as_str() {
                    "время" | "time" => 386,
                    "игрок" | "player" => 520,
                    "фракция" | "faction" => 918,
                    "статус" | "status" => 1088,
                    "локация" | "location" => 170,
                    _ => continue,
                },
                1 if *y >= 165 => match word.as_str() {
                    "урон"
                    | "км"
                    | "частей"
                    | "количество"
                    | "тел"
                    | "здоровья"
                    | "переломов"
                    | "наименее"
                    | "боеприпасов"
                    | "убийств"
                    | "damage"
                    | "ammo"
                    | "distance"
                    | "hits"
                    | "health" => 302,
                    _ => continue,
                },
                2 if *y >= 310 => match word.as_str() {
                    "боевой"
                    | "уничтожение"
                    | "попадания"
                    | "исследовательский"
                    | "нанесенный"
                    | "лечение"
                    | "употребление"
                    | "combat"
                    | "healing"
                    | "hits"
                    | "experience" => 460,
                    _ => continue,
                },
                _ => continue,
            };
            let dx = x - expected;
            if dx.abs() > 40 {
                continue;
            }
            offsets.push(dx);
            if kind == 0 {
                vertical.push(y - 219);
                if expected == 520 {
                    name.push(dx)
                }
            }
        }
        let median = |v: &mut Vec<i32>| {
            v.sort();
            v.get(v.len() / 2).copied().unwrap_or_default()
        };
        let dx = median(&mut offsets);
        let dy = median(&mut vertical);
        let nx = name.first().copied().unwrap_or(dx);
        let clean = |v: i32| if v.abs() <= 3 { 0 } else { v };
        let current = [clean(dx), clean(dy), clean(nx)];
        if !offsets.is_empty()
            && let Some(old) = self.cache.get(&self.key(kind))
            && old.iter().all(|n| (-40..=40).contains(n))
            && (old[0] - dx).abs() <= 4
            && (old[1] - dy).abs() <= 4
            && (name.is_empty() || (old[2] - nx).abs() <= 4)
        {
            return Some(*old);
        }
        (offsets.iter().filter(|x| (**x - dx).abs() <= 4).count() >= 2).then_some(current)
    }
    pub(super) fn remember(&mut self, kind: usize, coords: Option<[i32; 3]>) {
        let Some(coords) = coords else { return };
        if self.source == (0, 0) || self.learned[kind] {
            return;
        }
        self.learned[kind] = true;
        let key = self.key(kind);
        if self.cache.get(&key) == Some(&coords) {
            return;
        }
        self.cache.insert(key.clone(), coords);
        if cfg!(test)
            && !path().is_some_and(|p| p.ancestors().any(|d| d.ends_with("raid-capture-qa")))
        {
            return;
        }
        if let Ok(_lock) = FILE_LOCK.lock()
            && self.generation == GENERATION.load(Ordering::Acquire)
            && let Some(path) = path()
        {
            let mut disk = read();
            if disk.len() >= 48 && !disk.contains_key(&key) {
                disk.pop_first();
            }
            disk.insert(key, coords);
            if let Ok(json) = serde_json::to_vec(&disk) {
                let _ = fs::write(path, json);
            }
        }
    }
}
#[test]
fn profiles_require_matching_evidence() {
    let mut c = Calibration::default();
    c.source = (1920, 1080);
    let marks = [(219, 530, "Игрок".into()), (219, 928, "Фракция".into())];
    assert!(c.resolve(0, &marks[..1]).is_none());
    let coords = c.resolve(0, &marks);
    assert_eq!(coords, Some([10, 0, 10]));
    c.remember(0, coords);
    assert_eq!(c.resolve(0, &marks[..1]), coords);
    assert!(c.resolve(0, &[(219, 520, "Игрок".into())]).is_none());
    c.source = (1280, 720);
    assert!(c.resolve(0, &marks[..1]).is_none());
}

#[test]
#[ignore = "isolated LOCALAPPDATA"]
fn calibration_roundtrip() {
    let dir = path().unwrap();
    assert!(dir.ancestors().any(|p| p.ends_with("raid-capture-qa")));
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let mut c = Calibration::default();
    c.select((1918, 1078));
    c.remember(0, Some([9, 0, 9]));
    let mut fresh = Calibration::default();
    fresh.select((1918, 1078));
    assert_eq!(
        fresh.resolve(0, &[(219, 529, "Игрок".into())]),
        Some([9, 0, 9])
    );
    assert!(reset());
    assert!(!dir.exists());
    fresh.select((1918, 1078));
    assert_eq!(fresh.resolve(0, &[(219, 529, "Игрок".into())]), None);
}
