//! Only structured values from post-raid UI are retained locally.
mod npc;
use crate::text;
pub(crate) use npc::{infer_killer, matches_faction, npc_type};
use serde::{Deserialize, Serialize};

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Kill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatal_hit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killer_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killer_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub killer_reportable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub killer_matched: bool,
    pub victims: Vec<String>,
    pub kills: Option<u32>,
    pub shots: Option<u32>,
    pub hits: Option<u32>,
    pub damage: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor_damage: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatal_hits: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy_bp: Option<u32>,
    pub meters: Option<u32>,
    pub seconds: Option<u32>,
    pub xp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pmc_level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub xp_parts: std::collections::BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub extra_stats: std::collections::BTreeMap<String, u32>,
    pub headshots: Option<u32>,
    pub health_centi: Option<u32>,
    pub fractures: Option<u32>,
    pub bodies: Option<u32>,
    pub safes: Option<u32>,
    pub weapons: Option<u32>,
    pub mods: Option<u32>,
    pub gear: Option<u32>,
}
/// A recorded count, a lower bound from actual rows, or no evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KillCount {
    Exact(u32),
    AtLeast(u32),
    Unknown,
}
impl KillCount {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Exact(n) => n.to_string(),
            Self::AtLeast(n) => format!("≥ {n}"),
            Self::Unknown => "—".into(),
        }
    }

    fn from_observed(n: u32, complete: bool) -> Self {
        if complete {
            Self::Exact(n)
        } else if n > 0 {
            Self::AtLeast(n)
        } else {
            Self::Unknown
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub level: u32,
    pub total: u32,
    pub remaining: u32,
    pub before_bp: u32,
    pub after_bp: u32,
}
pub const EXTRA_STATS: &[(&str, &str, &str)] = &[
    (
        "throwables",
        "Метательного оружия найдено",
        "Throwables found",
    ),
    ("lost_parts", "Частей тела потеряно", "Body parts lost"),
    ("exhaustion", "Истощений", "Exhaustion"),
    ("drinks", "Выпито напитков", "Drinks consumed"),
    ("food", "Принято пищи", "Food eaten"),
    ("meds", "Медикаментов использовано", "Meds used"),
    ("provisions", "Провианта найдено", "Provisions found"),
    ("barter", "Товаров на обмен найдено", "Barter items found"),
    ("scavs", "Убито Диких", "Scavs killed"),
    ("streak", "Лучшая серия убийств", "Best kill streak"),
    (
        "rifles",
        "Убийств из штурмовых винтовок",
        "Assault rifle kills",
    ),
];
pub const XP_FIELDS: &[(&str, &str, &str)] = &[
    ("combat", "Боевой опыт", "Combat XP"),
    ("eliminations", "Уничтожение противников", "Eliminations"),
    ("headshots", "Попадания в голову", "Headshots"),
    ("streak", "Серия убийств", "Kill streak"),
    ("heavy_damage", "Тяжёлый урон", "Heavy damage"),
    ("exploration", "Исследовательский опыт", "Exploration"),
    ("exit", "Выход из локации", "Extraction"),
    ("healing", "Лечение и уход", "Healing and care"),
    ("treatment", "Лечение", "Healing"),
    ("food", "Употребление еды", "Eating"),
    ("drink", "Употребление воды", "Drinking"),
    ("looting", "Опыт за нахождение предметов", "Looting"),
    ("search", "Обыск", "Searching"),
    ("items", "Подбор предметов", "Items collected"),
    ("base", "Базовый опыт", "Base XP"),
    ("bonus_pct", "Бонус к опыту", "XP bonus"),
];
pub(crate) fn faction(s: &str) -> Option<&'static str> {
    let key = s
        .to_lowercase()
        .replace('ё', "е")
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect::<String>();
    Some(match key.as_str() {
        "дикий" | "дикие" | "scav" | "scavs" | "playerscav" | "челобот" => "SCAV",
        "bear" | "беар" | "веар" => "BEAR",
        "usec" | "юсек" | "усек" => "USEC",
        "чвк" | "pmc" => "PMC",
        "ruaf" | "af" | "всрф" => "RUAF",
        "курьер" | "smuggler" => "SMUGGLER",
        "untar" | "унтар" | "оон" | "миротворец" => "UNTAR",
        "босс" | "богг" | "boss" | "scavboss" => "BOSS",
        "снайпер" | "дикийснайпер" | "sniper" | "sniperscav" | "scavsniper" => {
            "SNIPER"
        }
        "рейдер" | "рейдеры" | "raider" | "raiders" | "scavraider" => "RAIDER",
        "охрана" | "охранник" | "свита" | "guard" | "bossguard" | "follower" => {
            "GUARD"
        }
        "отступник" | "отступники" | "rogue" | "rogues" => "ROGUE",
        "сектант" | "сектанты" | "cultist" | "cultists" | "жрец" | "cultistpriest"
        | "cultistwarrior" => "CULTIST",
        "blackdivision" | "черныйотряд" | "чернаядивизия" | "черныйдивизион" | "блэкдивижн" => {
            "BLACK_DIVISION"
        }
        "зараженный" | "зомби" | "infected" | "zombie" => "INFECTED",
        "головорез" | "goon" | "goons" => "GOON",
        _ => return None,
    })
}

fn clock(s: &str) -> Option<u32> {
    let mut parts = s.trim_matches(|c: char| !c.is_ascii_digit()).split(':');
    let h = parts.next()?.parse::<u32>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let sec = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || h > 3 || m > 59 || sec > 59 {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}
fn number(s: &str) -> Option<u32> {
    let x = s
        .trim_matches(|c: char| !c.is_ascii_digit())
        .replace(',', ".")
        .parse::<f64>()
        .ok()?;
    (x <= 100000.).then(|| x.round() as u32)
}
impl Stats {
    // Resolve the original readings on load too, so older journal entries
    // benefit from updated aliases without a database migration.
    pub fn resolve_npcs(&mut self) {
        let aligned = self.details.len() == self.victims.len();
        for (i, kill) in self.details.iter_mut().enumerate() {
            kill.npc_id = kill
                .name
                .as_deref()
                .filter(|_| aligned)
                .and_then(|name| npc::identity(name, &self.victims[i]))
                .map(str::to_owned);
        }
        if !self.killer_matched
            && !self.killer_reportable
            && !matches!(self.killer_type.as_deref(), Some("PMC" | "BEAR" | "USEC"))
        {
            self.killer_type = self
                .killer
                .as_deref()
                .and_then(|n| infer_killer(n, false))
                .map(str::to_owned);
        }
        self.killer_id = self
            .killer
            .as_deref()
            .zip(self.killer_type.as_deref())
            .and_then(|(name, kind)| npc::identity(name, kind))
            .map(str::to_owned);
    }

    pub fn match_killer(&mut self) {
        let Some(name) = self.killer.as_deref() else {
            return;
        };
        if self.details.len() != self.victims.len() {
            return;
        }
        let player = matches!(self.killer_type.as_deref(), Some("PMC" | "BEAR" | "USEC"));
        let mut matches = self
            .details
            .iter()
            .zip(&self.victims)
            .filter(|(k, f)| {
                k.name.as_deref() == Some(name)
                    && f.as_str() != "UNKNOWN"
                    && (!player || matches!(f.as_str(), "PMC" | "BEAR" | "USEC"))
                    && (!self.killer_reportable
                        || matches!(f.as_str(), "PMC" | "BEAR" | "USEC" | "SCAV"))
            })
            .map(|(_, f)| f);
        if let Some(first) = matches.next()
            && matches.all(|v| v == first)
        {
            self.killer_type = Some(first.clone());
            self.killer_matched = true;
        }
    }

    pub fn parse(lines: &[String]) -> Self {
        let mut result = Self::default();
        let joined = lines.join(" ").to_lowercase().replace('ё', "е");
        if ![
            "рейд окончен",
            "рейд завершен",
            "raid ended",
            "raid exit status",
        ]
        .iter()
        .any(|k| joined.contains(k))
        {
            return result;
        }
        let list = joined.contains("убитые")
            || joined.contains("убийств")
            || joined.contains("список убит")
            || joined.contains("kill list")
            || joined.contains("kills")
            || joined.contains("фракция")
            || joined.contains("faction")
            || joined.contains("сторона")
            || joined.contains("статус");
        for l in lines {
            let row = l.to_lowercase().replace('ё', "е");
            let words: Vec<_> = row.split_whitespace().collect();
            if words.len() < 2 {
                continue;
            }
            let time = words.iter().find_map(|s| clock(s));
            let indexed = words[0]
                .trim_end_matches('.')
                .parse::<u32>()
                .is_ok_and(|n| (1..=100).contains(&n));
            if list && (time.is_some() || indexed) && words.len() >= 3 {
                let faction = words
                    .iter()
                    .skip(1)
                    .filter_map(|s| faction(s))
                    .collect::<Vec<_>>();
                if faction.len() == 1 {
                    result.victims.push(faction[0].to_owned());
                }
                continue;
            }
            let has = |keys: &[&str]| keys.iter().any(|k| row.contains(k));
            if has(&["raid time", "время рейда", "time in raid", "время в рейде"])
            {
                result.seconds = time;
                continue;
            }
            let Some(v) = words.iter().rev().take(2).find_map(|s| number(s)) else {
                continue;
            };
            if has(&[
                "пройденное расстояние",
                "пройденная дистанция",
                "пройдено",
                "distance traveled",
                "distance travelled",
                "пройденный путь",
            ]) {
                let distance = if has(&["км", "km"]) {
                    words
                        .iter()
                        .rev()
                        .take(2)
                        .find_map(|s| {
                            s.trim_matches(|c: char| !c.is_ascii_digit())
                                .replace(',', ".")
                                .parse::<f64>()
                                .ok()
                        })
                        .map(|n| (n * 1000.).round() as u32)
                } else {
                    Some(v)
                };
                result.meters = distance.filter(|n| *n <= 100000)
            } else if has(&[
                "ammo used",
                "shots fired",
                "израсходовано боеприпасов",
                "боеприпасов израсходовано",
                "израсходовано патронов",
                "боеприпасов использовано",
                "произведено выстрелов",
                "выстрелов",
            ]) && v < 10000
            {
                result.shots = Some(v)
            } else if has(&["hit count", "попаданий", "число попаданий"])
                && !has(&["точность", "%", "голов"])
                && v < 10000
            {
                result.hits = Some(v)
            } else if has(&[
                "damage dealt to body",
                "нанесено урона телу",
                "урон по телу",
                "урон телу",
                "урон нанесенный по телу",
            ]) {
                result.damage = Some(v)
            } else if words.len() == 2
                && matches!(
                    words[0].trim_end_matches(':'),
                    "kills" | "убийства" | "убийств" | "убито"
                )
                && v <= 100
            {
                result.kills = Some(v)
            }
        }
        result
    }
    pub fn has_numbers(&self) -> bool {
        [
            self.kills,
            self.shots,
            self.hits,
            self.damage,
            self.armor_damage,
            self.fatal_hits,
            self.accuracy_bp,
            self.meters,
            self.seconds,
            self.xp,
            self.pmc_level,
            self.headshots,
            self.health_centi,
            self.fractures,
            self.bodies,
            self.safes,
            self.weapons,
            self.mods,
            self.gear,
        ]
        .iter()
        .any(Option::is_some)
            || !self.xp_parts.is_empty()
            || self.progress.is_some()
    }
    // A kill list is not the game's XP counter. Only use complete, ordered records for display.
    pub fn head_kills(&self) -> Option<u32> {
        let n = self.kills? as usize;
        if n == 0 || n != self.details.len() || n != self.victims.len() {
            return None;
        }
        let mut heads = 0;
        for (i, d) in self.details.iter().enumerate() {
            if d.index != i as u32 + 1 {
                return None;
            }
            let hit = d.hit.as_deref()?;
            if matches!(
                hit,
                "head"
                    | "head_neck"
                    | "head_throat"
                    | "eyes"
                    | "top"
                    | "jaw"
                    | "ears"
                    | "nape"
                    | "face"
            ) {
                heads += 1;
            } else if body_label(Some(hit)) == "—" {
                return None;
            }
        }
        Some(heads)
    }
    fn observed_kills(&self) -> u32 {
        // A numbered row proves at least that many kills, even if preceding
        // rows were skipped. Legacy details may have no faction or index.
        self.details
            .iter()
            .map(|d| d.index)
            .max()
            .unwrap_or(0)
            .max(self.victims.len() as u32)
            .max(u32::from(!self.details.is_empty()))
    }

    pub(crate) fn kill_total(&self) -> KillCount {
        let rows = self.observed_kills();
        match self.kills {
            Some(0) if self.xp_parts.get("eliminations").is_some_and(|n| *n > 0) => {
                KillCount::from_observed(rows, false)
            }
            Some(n) if n >= rows => KillCount::Exact(n),
            _ => KillCount::from_observed(rows, false),
        }
    }

    fn faction_count(&self, wanted: &[&str], ambiguous: &[&str]) -> KillCount {
        let n = self
            .victims
            .iter()
            .filter(|v| wanted.contains(&v.as_str()))
            .count() as u32;
        let complete = self.kill_total() == KillCount::Exact(self.victims.len() as u32)
            && self.details.len() <= self.victims.len()
            && self.victims.iter().all(|v| {
                matches!(
                    v.as_str(),
                    "PMC"
                        | "USEC"
                        | "BEAR"
                        | "SCAV"
                        | "BOSS"
                        | "SNIPER"
                        | "RAIDER"
                        | "ROGUE"
                        | "GUARD"
                        | "CULTIST"
                        | "UNTAR"
                        | "BLACK_DIVISION"
                        | "INFECTED"
                        | "GOON"
                        | "SMUGGLER"
                        | "RUAF"
                ) && !ambiguous.contains(&v.as_str())
            });
        KillCount::from_observed(n, complete)
    }

    pub(crate) fn pmc_kills(&self) -> KillCount {
        self.faction_count(&["PMC", "USEC", "BEAR"], &[])
    }

    pub(crate) fn other_kills(&self) -> KillCount {
        self.faction_count(
            &[
                "SCAV",
                "BOSS",
                "SNIPER",
                "RAIDER",
                "ROGUE",
                "GUARD",
                "CULTIST",
                "UNTAR",
                "BLACK_DIVISION",
                "INFECTED",
                "GOON",
                "SMUGGLER",
                "RUAF",
            ],
            &[],
        )
    }

    pub fn faction_lines(&self) -> Vec<String> {
        let mut lines = vec![];
        if !self.victims.is_empty() {
            let n = self.victims.len();
            match self.kill_total() {
                KillCount::Exact(k) if k as usize != n => {
                    lines.push(format!(
                        "{} {n} / {k}",
                        text("Прочитано строк", "Rows read")
                    ));
                }
                KillCount::AtLeast(k) => lines.push(format!(
                    "{} {k} · {} {n} · {}",
                    text("Убийств не менее", "At least"),
                    text("Прочитано строк", "Rows read"),
                    text("список неполный", "partial list")
                )),
                _ => {}
            }
            let n = |s: &str| self.victims.iter().filter(|v| *v == s).count();
            lines.push(format!(
                "USEC {}   ·   BEAR {}   ·   {} {}",
                self.faction_count(&["USEC"], &["PMC"]).label(),
                self.faction_count(&["BEAR"], &["PMC"]).label(),
                text("Дикие", "Scavs"),
                self.faction_count(&["SCAV"], &[]).label()
            ));
            let mut other = vec![];
            for (key, name) in [
                ("UNTAR", "UNTAR"),
                ("BLACK_DIVISION", "Black Division"),
                ("GOON", text("Головорезы", "Goons")),
                ("INFECTED", text("Заражённые", "Infected")),
                ("UNKNOWN", text("Фракция неизвестна", "Unknown faction")),
                ("BOSS", text("Боссы", "Bosses")),
                ("SNIPER", text("Снайперы", "Snipers")),
                ("RAIDER", text("Рейдеры", "Raiders")),
                ("GUARD", text("Свита", "Guards")),
                ("ROGUE", text("Отступники", "Rogues")),
                ("CULTIST", text("Сектанты", "Cultists")),
            ] {
                if n(key) > 0 {
                    let count = if key == "UNKNOWN" {
                        n(key).to_string()
                    } else {
                        self.faction_count(&[key], &[]).label()
                    };
                    other.push(format!("{name} {count}"))
                }
            }
            if !other.is_empty() {
                lines.extend(other.chunks(3).map(|c| c.join(" · ")));
            }
        }
        lines
    }
}
#[test]
fn kill_counts_distinguish_zero_partial_and_unknown() {
    use KillCount::*;
    let cases: &[(Option<u32>, &[&str], KillCount, KillCount)] = &[
        (None, &[], Unknown, Unknown),
        (Some(0), &[], Exact(0), Exact(0)),
        (Some(4), &[], Exact(4), Unknown),
        (Some(2), &["SCAV", "BOSS"], Exact(2), Exact(0)),
        (Some(2), &["PMC", "SCAV"], Exact(2), Exact(1)),
        (Some(2), &["SCAV", "UNKNOWN"], Exact(2), Unknown),
        (Some(2), &["BEAR", "UNKNOWN"], Exact(2), AtLeast(1)),
        (Some(4), &["SCAV"], Exact(4), Unknown),
        (Some(4), &["USEC"], Exact(4), AtLeast(1)),
        (None, &["SCAV", "PMC"], AtLeast(2), AtLeast(1)),
        (Some(0), &["SCAV"], AtLeast(1), Unknown),
        (Some(1), &["FUTURE_FACTION"], Exact(1), Unknown),
    ];
    for &(kills, victims, total, pmc) in cases {
        let stats = Stats {
            kills,
            victims: victims.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        assert_eq!(stats.kill_total(), total);
        assert_eq!(stats.pmc_kills(), pmc);
    }
    assert_eq!(Exact(0).label(), "0");
    assert_eq!(Unknown.label(), "—");
    assert_eq!(AtLeast(2).label(), "≥ 2");
    let stats = Stats {
        kills: Some(1),
        victims: vec!["PMC".into()],
        ..Default::default()
    };
    assert_eq!(stats.faction_count(&["BEAR"], &["PMC"]), Unknown);
    assert_eq!(stats.faction_count(&["SCAV"], &[]), Exact(0));
    // No false exact-zero or count when older records contain conflicting rows.
    let sparse = Stats {
        kills: Some(1),
        victims: vec!["SCAV".into()],
        details: vec![Kill {
            index: 3,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(sparse.kill_total(), AtLeast(3));
    assert_eq!(sparse.pmc_kills(), Unknown);
    let no_faction = Stats {
        kills: Some(0),
        details: vec![Kill {
            index: 1,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(no_faction.kill_total(), AtLeast(1));
    assert_eq!(no_faction.pmc_kills(), Unknown);
    let mut legacy_conflict = Stats {
        kills: Some(0),
        ..Default::default()
    };
    legacy_conflict.xp_parts.insert("eliminations".into(), 300);
    assert_eq!(legacy_conflict.kill_total(), Unknown);
    assert_eq!(legacy_conflict.pmc_kills(), Unknown);
    legacy_conflict.xp_parts.clear();
    legacy_conflict.xp_parts.insert("combat".into(), 300);
    assert_eq!(legacy_conflict.kill_total(), Exact(0));
    let contradictory = Stats {
        kills: Some(0),
        victims: vec!["SCAV".into()],
        ..Default::default()
    };
    assert!(
        !contradictory
            .faction_lines()
            .iter()
            .any(|s| s.contains("1 / 0"))
    );
}

#[derive(Default)]
pub struct Confirm {
    pub result: Stats,
    previous: Option<Stats>,
}
impl Confirm {
    pub fn observe(&mut self, s: Stats) {
        if let Some(p) = &self.previous {
            if s.victims == p.victims && s.victims.len() > self.result.victims.len() {
                self.result.victims = s.victims.clone()
            }
            macro_rules! field {
                ($f:ident) => {
                    if s.$f.is_some() && s.$f == p.$f {
                        self.result.$f = s.$f;
                    }
                };
            }
            field!(kills);
            field!(shots);
            field!(hits);
            field!(meters);
            field!(seconds);
            field!(xp);
            field!(pmc_level);
            field!(damage);
        }
        self.previous = Some(s);
    }
}
#[test]
fn bilingual_pages() {
    let mut c = Confirm::default();
    let page = Stats::parse(&[
        "РЕЙД ОКОНЧЕН".into(),
        "Убитые".into(),
        "1 00:01:03 name USEC".into(),
        "2 00:02:15 nick BEAR".into(),
        "3 00:04:36 кто-то Дикий".into(),
    ]);
    c.observe(page.clone());
    assert!(c.result.victims.is_empty());
    c.observe(page);
    assert_eq!(c.result.victims, ["USEC", "BEAR", "SCAV"]);
    let p = Stats::parse(&[
        "RAID ENDED".into(),
        "Ammo used 36".into(),
        "Hit count 11".into(),
        "Distance traveled 2.45 km".into(),
        "Time in raid 00:16:23".into(),
    ]);
    c.observe(p.clone());
    c.observe(p);
    assert_eq!(
        (
            c.result.shots,
            c.result.hits,
            c.result.meters,
            c.result.seconds
        ),
        (Some(36), Some(11), Some(2450), Some(983))
    );
    assert_eq!(Stats::parse(&["Kills 45".into()]), Stats::default());
}

#[test]
fn bilingual_factions() {
    for (a, b, kind) in [
        ("БЕАР", "BEAR", "BEAR"),
        ("юсек", "USEC", "USEC"),
        ("ЧВК", "PMC", "PMC"),
        ("Дикий", "SCAV", "SCAV"),
        ("Сектант", "Cultist", "CULTIST"),
        ("Босс", "Boss", "BOSS"),
        ("Рейдер", "Raider", "RAIDER"),
        ("Чёрная дивизия", "Black Division", "BLACK_DIVISION"),
        ("Охрана", "Boss Guard", "GUARD"),
        ("Свита", "Follower", "GUARD"),
        ("Снайпер", "Sniper", "SNIPER"),
        ("Отступник", "Rogue", "ROGUE"),
        ("Заражённый", "Infected", "INFECTED"),
        ("Головорез", "Goon", "GOON"),
        ("Миротворец", "UNTAR", "UNTAR"),
    ] {
        assert_eq!(faction(a), Some(kind));
        assert_eq!(faction(b), Some(kind));
    }
    assert_eq!(faction("future event"), None);
}

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kill {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
    pub index: u32,
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npc_id: Option<String>,
    #[serde(default)]
    pub weapon: Option<String>,
    pub elapsed: Option<u32>,
    pub hit: Option<String>,
    pub distance: Option<String>,
}

impl Kill {
    pub fn status(&mut self, raw: &str, details: bool) {
        let line = raw.to_lowercase().replace('ё', "е");
        let body = body_part(&line);
        if self.hit.is_none() {
            self.hit = body.map(str::to_owned);
        }
        if !details {
            return;
        }
        if self.weapon.is_none()
            && let Some((_, tail)) = raw.split_once(['(', '['])
            && let Some((weapon, _)) = tail.split_once(',')
        {
            let weapon = weapon.trim().replace("НК ", "HK ").replace("Нк ", "HK ");
            let weapon = if weapon.chars().any(|c| c.is_ascii_alphabetic()) {
                weapon
                    .replace('А', "A")
                    .replace('К', "K")
                    .replace('Н', "H")
                    .replace('М', "M")
                    .replace('С', "C")
                    .replace('В', "B")
                    .replace('Р', "P")
            } else {
                weapon
            };
            if ![" м", " m", " М", " M"].iter().any(|q| weapon.ends_with(q))
                && (2..=36).contains(&weapon.chars().count())
                && weapon
                    .chars()
                    .all(|c| c.is_alphanumeric() || " .-/".contains(c))
                && body_part(&weapon).is_none()
            {
                self.weapon = Some(weapon);
            }
        }
        let clean = line.trim_end_matches([')', ']', '.', ' ']);
        if let Some(prefix) = clean.strip_suffix(['м', 'm']) {
            let n = prefix
                .trim_end()
                .rsplit([' ', '('])
                .next()
                .unwrap_or("")
                .replace(',', ".");
            if n.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                && n.parse::<f32>().is_ok_and(|v| v > 0. && v <= 3000.)
            {
                self.distance.get_or_insert(n);
            }
        }
    }
    pub fn hit_label(&self) -> &'static str {
        body_label(self.hit.as_deref())
    }
}
pub fn body_part(raw: &str) -> Option<&'static str> {
    let l = raw.to_lowercase().replace('ё', "е");
    let words = l.split(|c: char| !c.is_alphabetic()).collect::<Vec<_>>();
    let has = |stems: &[&str]| words.iter().any(|w| stems.iter().any(|s| w.starts_with(s)));
    let right = has(&["прав", "right"]) || words.contains(&"пр") || words.contains(&"r");
    let left = has(&["лев", "left"])
        || words.contains(&"л")
        || words.contains(&"лв")
        || words.contains(&"лев")
        || words.contains(&"l");
    let head = has(&["голов", "head"]);
    let chest = has(&["груд", "thorax", "chest"]);
    let stomach = has(&["живот", "stomach"]);
    if has(&["горл", "throat"]) {
        Some(if head {
            "head_throat"
        } else if chest {
            "thorax_throat"
        } else {
            "throat"
        })
    } else if has(&["шея", "шею", "neck"]) {
        Some(if head {
            "head_neck"
        } else if chest {
            "thorax_neck"
        } else {
            "neck"
        })
    } else if has(&["подмыш", "armpit"]) {
        Some(if left {
            "left_pit"
        } else if right {
            "right_pit"
        } else {
            "pit"
        })
    } else if head {
        Some(if has(&["глаз", "eyes"]) {
            "eyes"
        } else if has(&["темен", "темя", "top"]) {
            "top"
        } else if has(&["челюст", "jaw"]) {
            "jaw"
        } else if has(&["уши", "ухо", "ears"]) {
            "ears"
        } else if has(&["затыл", "nape"]) {
            "nape"
        } else if has(&["лицо", "face"]) {
            "face"
        } else {
            "head"
        })
    } else if has(&["пах", "groin"]) {
        Some("groin")
    } else if has(&["ягодиц", "buttocks"]) {
        Some("buttocks")
    } else if chest || stomach {
        let back = has(&["спин", "back"]);
        let front = has(&["перед", "front"]);
        Some(match (chest, back, front, left, right) {
            (true, true, ..) => "thorax_back",
            (false, true, ..) => "stomach_back",
            (true, _, true, ..) => "thorax_front",
            (false, _, true, ..) => "stomach_front",
            (true, _, _, true, _) => "thorax_left",
            (false, _, _, true, _) => "stomach_left",
            (true, _, _, _, true) => "thorax_right",
            (false, _, _, _, true) => "stomach_right",
            (true, ..) => "thorax",
            _ => "stomach",
        })
    } else if has(&["рук"]) || words.contains(&"arm") {
        Some(if right {
            "right_arm"
        } else if left {
            "left_arm"
        } else {
            "arm"
        })
    } else if has(&["ног"]) || words.contains(&"leg") {
        Some(if right {
            "right_leg"
        } else if left {
            "left_leg"
        } else {
            "leg"
        })
    } else {
        None
    }
}
pub fn body_label(part: Option<&str>) -> &'static str {
    match part {
        Some("top") => text("Голова, темя", "Head, top of the head"),
        Some("jaw") => text("Голова, челюсть", "Head, jaws"),
        Some("ears") => text("Голова, уши", "Head, ears"),
        Some("nape") => text("Голова, затылок", "Head, nape"),
        Some("face") => text("Голова, лицо", "Head, face"),
        Some("pit") => text("Подмышка", "Armpit"),
        Some("left_pit") => text("Левая подмышка", "Left armpit"),
        Some("right_pit") => text("Правая подмышка", "Right armpit"),
        Some("groin") => text("Живот, пах", "Stomach, groin"),
        Some("buttocks") => text("Живот, ягодицы", "Stomach, buttocks"),
        Some("neck") => text("Шея", "Neck"),
        Some("head_neck") => text("Голова, шея", "Head, neck"),
        Some("thorax_neck") => text("Грудь, шея", "Thorax, neck"),
        Some("throat") => text("Горло", "Throat"),
        Some("head_throat") => text("Голова, горло", "Head, throat"),
        Some("thorax_throat") => text("Грудь, горло", "Thorax, throat"),
        Some("thorax_left") => text("Грудь, слева", "Thorax, left"),
        Some("thorax_right") => text("Грудь, справа", "Thorax, right"),
        Some("thorax_back") => text("Грудь, со спины", "Thorax, back"),
        Some("thorax_front") => text("Грудь, спереди", "Thorax, front"),
        Some("stomach_left") => text("Живот, слева", "Stomach, left"),
        Some("stomach_right") => text("Живот, справа", "Stomach, right"),
        Some("stomach_back") => text("Живот, со спины", "Stomach, back"),
        Some("stomach_front") => text("Живот, спереди", "Stomach, front"),
        Some("eyes") => text("Голова, глаза", "Head, eyes"),
        Some("left_arm") => text("Левая рука", "Left arm"),
        Some("right_arm") => text("Правая рука", "Right arm"),
        Some("left_leg") => text("Левая нога", "Left leg"),
        Some("right_leg") => text("Правая нога", "Right leg"),
        Some("head") => text("Голова", "Head"),
        Some("thorax") => text("Грудь", "Thorax"),
        Some("stomach") => text("Живот", "Stomach"),
        Some("arm") => text("Рука", "Arm"),
        Some("leg") => text("Нога", "Leg"),
        Some("body") => text("Тело", "Body"),
        _ => "—",
    }
}

#[test]
fn hit_zones() {
    for (raw, expected) in [
        ("Head, Top of the head", "top"),
        ("Голова, теменная часть", "top"),
        ("Head, Jaws", "jaw"),
        ("Голова, уши", "ears"),
        ("Thorax, Throat", "thorax_throat"),
        ("пр.рук", "right_arm"),
        ("лев. ног.", "left_leg"),
        ("правая нога", "right_leg"),
        ("Left arm", "left_arm"),
        ("живот", "stomach"),
        ("голова, глаза", "eyes"),
        ("в голову", "head"),
        ("грудная клетка", "thorax"),
    ] {
        assert_eq!(body_part(raw), Some(expected));
    }
    assert_eq!(body_part("Убит (AK, 4 м)"), None);
}

#[test]
fn head_kills_require_every_row() {
    let mut s = Stats {
        kills: Some(2),
        victims: vec!["SCAV".into(); 2],
        details: vec![
            Kill {
                index: 1,
                hit: Some("head".into()),
                ..Default::default()
            },
            Kill {
                index: 2,
                hit: Some("thorax".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert_eq!(s.head_kills(), Some(1));
    assert_eq!(s.headshots, None);
    s.details[1].index = 3;
    assert_eq!(s.head_kills(), None);
    s.details[1].index = 2;
    s.details[0].hit = None;
    assert_eq!(s.head_kills(), None);
}

#[test]
fn killer_evidence() {
    for (name, report, expected) in [
        ("Тайпан", false, Some("RAIDER")),
        ("Salobon", false, Some("GUARD")),
        ("Салобон", false, Some("GUARD")),
        ("Килла", false, Some("BOSS")),
        ("Секач", false, None),
        ("Balu", false, None),
        ("Victor Silva", false, Some("UNTAR")),
        ("Nick_22", true, Some("PMC")),
        ("Killa", true, Some("PMC")),
        ("Степан Тихий", false, Some("SCAV")),
        ("Nick_22", false, None),
    ] {
        assert_eq!(infer_killer(name, report), expected, "{name}");
    }
    let mut s = Stats {
        killer: Some("Balu".into()),
        victims: vec!["GUARD".into(), "RAIDER".into()],
        details: vec![
            Kill {
                name: Some("Balu".into()),
                ..Default::default()
            };
            2
        ],
        ..Default::default()
    };
    s.match_killer();
    assert!(s.killer_type.is_none() && !s.killer_matched);
    s.details[0].name = None;
    s.match_killer();
    assert!(s.killer_matched);
    assert_eq!(s.killer_type.as_deref(), Some("RAIDER"));
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capture {
    pub ocr: u16,
    pub pages: [u8; 4],
    pub unclassified: u16,
    pub dropped: u16,
    pub expected: Option<u16>,
}

impl Stats {
    pub fn record_capture(&mut self, seen: [bool; 4], unclassified: u16, expected: Option<u32>) {
        // Only a positively identified screen can earn a partial/complete status.
        let status = |i: usize, any: bool, all: bool| {
            if !seen[i] {
                0
            } else if all {
                3
            } else if any {
                2
            } else {
                1
            }
        };
        let battle = [self.shots, self.hits, self.damage];
        let complete_rows = expected.is_some_and(|n| {
            n as usize == self.details.len() && self.details.iter().map(|d| d.index).eq(1..=n)
        });
        self.capture = Some(Capture {
            ocr: 1,
            pages: [
                status(0, self.seconds.is_some() || self.fatal_hit.is_some(), false),
                status(1, !self.details.is_empty(), complete_rows),
                status(
                    2,
                    battle.iter().any(Option::is_some),
                    battle.iter().all(Option::is_some),
                ),
                status(
                    3,
                    !self.xp_parts.is_empty() || self.progress.is_some(),
                    self.xp.is_some() && self.xp_parts.contains_key("combat"),
                ),
            ],
            unclassified,
            dropped: 0,
            expected: expected.and_then(|n| u16::try_from(n).ok()),
        });
    }
}
