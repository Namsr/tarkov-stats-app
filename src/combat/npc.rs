//! Offline NPC identities. An alias can have several factions or owners.
use std::{collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Entry {
    faction: &'static str,
    id: &'static str,
}

static CATALOG: LazyLock<HashMap<&'static str, Vec<Entry>>> = LazyLock::new(|| {
    let mut groups = HashMap::<_, Vec<_>>::new();
    #[cfg(not(feature = "signing"))]
    let aliases = include_str!("../killer_names.tsv");
    #[cfg(feature = "signing")]
    let aliases = "";
    for row in aliases.lines() {
        let mut cols = row.split('\t');
        let faction = cols.next().unwrap();
        let id = cols.next().unwrap();
        let alias = cols.next().unwrap();
        groups.entry(alias).or_default().push(Entry { faction, id });
    }
    groups
});

fn normalize(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace('ё', "е")
}

fn candidates(name: &str) -> &'static [Entry] {
    let key = normalize(name);
    let exact = CATALOG.get(key.as_str());
    exact
        .or_else(|| {
            let (first, last) = key.split_once(' ')?;
            if !first.chars().all(char::is_alphabetic) {
                return None;
            }
            CATALOG.get(format!("* {last}").as_str())
        })
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn unique(mut values: impl Iterator<Item = &'static str>) -> Option<&'static str> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

pub(crate) fn npc_type(name: &str) -> Option<&'static str> {
    unique(candidates(name).iter().map(|e| e.faction))
}

fn compatible(e: &Entry, faction: &str) -> bool {
    e.faction == faction || (faction == "BOSS" && e.id.starts_with("boss/"))
}

pub(crate) fn matches_faction(name: &str, faction: &str) -> bool {
    candidates(name).iter().any(|e| compatible(e, faction))
}

// A class can be known even when its specific owner is ambiguous.
// Never promote a guard to the boss they protect or override a player tag.
pub(super) fn identity(name: &str, faction: &str) -> Option<&'static str> {
    unique(
        candidates(name)
            .iter()
            .filter(|e| compatible(e, faction))
            .map(|e| e.id),
    )
}

pub(crate) fn infer_killer(name: &str, reported: bool) -> Option<&'static str> {
    if reported && name.is_ascii() && !name.contains(' ') {
        return Some("PMC");
    }
    if !reported {
        let entries = candidates(name);
        if !entries.is_empty() {
            return unique(entries.iter().map(|e| e.faction));
        }
    }
    if name.split_whitespace().count() == 2
        && name
            .chars()
            .all(|c| matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'|' '|'-'))
    {
        return Some("SCAV");
    }
    None
}

#[cfg(all(test, not(feature = "signing")))]
mod tests {
    use super::*;
    use crate::combat::{Kill, Stats};

    #[test]
    #[ignore = "read-only check of a local journal"]
    fn local_npc_history() {
        let dir = std::path::PathBuf::from(std::env::var_os("EFT_REPLAY").unwrap());
        let db = rusqlite::Connection::open_with_flags(
            dir.parent().unwrap().join("journal.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let raids = crate::rows(&db, false).unwrap();
        let mut totals = std::collections::BTreeMap::new();
        for r in &raids {
            let Some(stats) = &r.combat else { continue };
            for kill in &stats.details {
                if let Some(id) = &kill.npc_id {
                    totals.entry(id).or_insert((0, 0)).0 += 1;
                }
            }
            if r.outcome.as_deref() == Some("killed")
                && let Some(id) = &stats.killer_id
            {
                totals.entry(id).or_insert((0, 0)).1 += 1;
            }
        }
        println!(
            "{} raids, NPC totals (kills, deaths) {totals:?}",
            raids.len()
        );
    }

    #[test]
    fn catalog_is_consistent() {
        let mut keys = std::collections::HashSet::new();
        for row in include_str!("../killer_names.tsv").lines() {
            let cols: Vec<_> = row.split('\t').collect();
            assert_eq!(cols.len(), 3);
            assert!(cols.iter().all(|s| !s.is_empty()));
            assert_eq!(normalize(cols[2]), cols[2]);
            assert!(keys.insert(row), "{row}");
            assert!(matches_faction(cols[2], cols[0]));
        }
        assert!(CATALOG.len() > 1300);
    }

    #[test]
    fn collisions_require_evidence() {
        assert_eq!(npc_type("Кабан"), None);
        assert_eq!(identity("Kaban", "BOSS"), Some("boss/kaban"));
        assert_eq!(identity("Кабан", "GUARD"), Some("guard/glukhar"));
        assert_eq!(identity("Kaban", "RAIDER"), Some("raider"));
        assert_eq!(identity("Тагилла", "PMC"), None);
        assert_eq!(identity("Tagilla", "USEC"), None);
        assert_eq!(identity("Tagilla", "GUARD"), None);
        assert_eq!(identity("Салобон", "GUARD"), Some("guard/glukhar"));
        assert_eq!(
            identity(" Пример   Заводской ", "GUARD"),
            Some("guard/reshala")
        );
        assert_eq!(
            identity("Shadow of Tagilla", "BOSS"),
            Some("boss/shadow_of_tagilla")
        );
        assert_eq!(identity("THE WEDGE", "BLACK_DIVISION"), Some("boss/wedge"));
        assert_eq!(identity("Тайпан", "RAIDER"), Some("raider"));
        assert_eq!(npc_type("Balu"), None);
        assert_eq!(npc_type("Tagilla_22"), None);
        assert_eq!(npc_type("Abyss"), Some("BLACK_DIVISION"));
        assert_eq!(npc_type("Zarnica"), Some("RUAF"));
    }

    #[test]
    fn player_emblem_excludes_boss_even_with_exact_name() {
        let mut s = Stats {
            killer: Some("Big Pipe".into()),
            killer_reportable: true,
            victims: vec!["GOON".into()],
            details: vec![Kill {
                name: Some("Big Pipe".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        s.match_killer();
        s.resolve_npcs();
        assert_eq!(s.details[0].npc_id.as_deref(), Some("boss/big_pipe"));
        assert!(s.killer_id.is_none());
        s.victims.clear();
        s.resolve_npcs();
        assert!(s.details[0].npc_id.is_none());
    }

    #[test]
    fn tagilla_record_from_old_and_new_local_rows() {
        let mut wins = 0;
        let mut losses = 0;
        for (i, name) in [
            "Tagilla",
            "Тагилла",
            "TAGILLA",
            "тагилла",
            "Тагила",
            "Тень Тагиллы",
            "Killa",
        ]
        .into_iter()
        .enumerate()
        {
            let mut s = Stats {
                victims: vec!["BOSS".into(), "PMC".into(), "GUARD".into()],
                details: [name, "Tagilla", "Салобон"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, n)| Kill {
                        index: i as u32 + 1,
                        name: Some(n.into()),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            if i < 3 {
                s.killer = Some(if i == 0 { "Tagilla" } else { "Тагилла" }.into());
                s.killer_type = Some("BOSS".into());
            }
            let mut old: Stats = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            old.resolve_npcs();
            let saved = serde_json::to_string(&old).unwrap();
            let new: Stats = serde_json::from_str(&saved).unwrap();
            wins += new
                .details
                .iter()
                .filter(|k| k.npc_id.as_deref() == Some("boss/tagilla"))
                .count();
            losses += usize::from(new.killer_id.as_deref() == Some("boss/tagilla"));
        }
        assert_eq!((wins, losses), (5, 3));
    }
}
