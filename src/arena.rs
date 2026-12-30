//! Local-only Arena sessions. Never insert into the EFT sync queue.
use crate::{RaidRow, logs::timestamp};
use std::{collections::BTreeMap, fs, io, path::Path};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    pub deaths: u32,
    pub finished: u32,
    pub party: Option<u32>,
    pub system: Option<&'static str>,
}

fn parse(lifecycle: &str, systems: &str) -> Vec<RaidRow> {
    let mut out = Vec::new();
    let mut map = None;
    let mut party = None;
    let mut scene = None;
    let mut active: Option<RaidRow> = None;
    let mut dead = false;
    for line in lifecycle.lines() {
        let Some((_, msg)) = line.split_once("|lifecycle|") else {
            continue;
        };
        let Some(time) = timestamp(line) else {
            continue;
        };
        if msg == "ApplicationState: Matching" {
            map = None;
            party = None;
            scene = None;
        } else if let Some((_, v)) = msg.split_once("Party size: ") {
            party = v.trim().parse().ok();
        } else if let Some((_, v)) = msg.split_once("maps/arena_") {
            map = v.split_once("_preset.bundle").map(|(slug, _)| slug);
            scene = Some(time);
        }
        if matches!(
            msg,
            "ApplicationState: Matching"
                | "ApplicationState: Idle"
                | "GameplayState: MatchEnd"
                | "ApplicationState: Gameplay"
        ) && let Some(mut row) = active.take()
        {
            if msg == "GameplayState: MatchEnd" {
                row.ended_at = Some(time.to_rfc3339());
            }
            out.push(row);
        }
        if msg == "ApplicationState: Gameplay"
            && let Some(slug) = map.take()
        {
            let system = systems.lines().find_map(|line| {
                if !line.contains("Enter system ") {
                    return None;
                }
                let at = timestamp(line)?;
                if Some(at) < scene || at > time {
                    return None;
                }
                if line.contains("ClientBlastGangBombSpawnSystem") {
                    Some("BlastGang")
                } else if line.contains("CapturePointClientViewSystem") {
                    Some("CapturePoint")
                } else {
                    None
                }
            });
            active = Some(RaidRow {
                combat: None,
                id: format!("arena-{}", time.timestamp_millis()),
                map: format!("arena-{slug}"),
                started_at: time.to_rfc3339(),
                ended_at: None,
                estimated_end: None,
                role: None,
                screen_seconds: None,
                outcome: None,
                mode: Some("Arena".into()),
                network: None,
                in_party: None,
                preparation: None,
                reconnects: 0,
                fast_reconnects: 0,
                arena: Some(Match {
                    party,
                    system,
                    ..Default::default()
                }),
            });
            dead = false;
        }
        if let Some(m) = active.as_mut().and_then(|r| r.arena.as_mut()) {
            match msg {
                "GameplayState: Dead" if !dead => {
                    m.deaths += 1;
                    dead = true;
                }
                "GameplayState: Running" => dead = false,
                "GameplayState: Finished" => m.finished += 1,
                _ => {}
            }
        }
    }
    out.extend(active);
    out
}
pub fn scan(root: &Path) -> io::Result<Vec<RaidRow>> {
    let mut rows = BTreeMap::new();
    let mut dirs = vec![root.to_owned()];
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && entry.file_name().to_string_lossy().starts_with("log_") {
            dirs.push(entry.path())
        }
    }
    for dir in dirs {
        let mut lifecycle = String::new();
        let mut systems = String::new();
        let mut files = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        files.sort_by_key(|e| e.file_name());
        for entry in files {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !entry.file_type()?.is_file() || !name.ends_with(".log") {
                continue;
            }
            let dest = if name.contains(" lifecycle_") {
                &mut lifecycle
            } else if name.contains(" gamemodeinfo_") {
                &mut systems
            } else {
                continue;
            };
            if crate::logs::old_file(&entry.path(), crate::IMPORT_START.get().copied()) {
                continue;
            }
            dest.push_str(&String::from_utf8_lossy(&fs::read(entry.path())?));
            dest.push('\n');
        }
        for row in parse(&lifecycle, &systems) {
            if crate::IMPORT_START.get().is_some_and(|t| {
                chrono::DateTime::parse_from_rfc3339(&row.started_at).map_or(true, |v| v < *t)
            }) {
                continue;
            }
            rows.insert(row.id.clone(), row);
        }
    }
    Ok(rows.into_values().rev().collect())
}
#[test]
fn arena_boundaries() {
    let events = [
        "Loading scene preset at path:maps/arena_bowl_preset.bundle",
        "ApplicationState: Gameplay",
        "GameplayState: Dead",
        "GameplayState: Dead",
        "GameplayState: Running",
        "GameplayState: Dead",
        "ApplicationState: Idle",
        "Loading scene preset at path:maps/arena_bay5_preset.bundle",
        "ApplicationState: Gameplay",
        "GameplayState: MatchEnd",
    ];
    let input = events
        .iter()
        .enumerate()
        .map(|(i, e)| format!("2026-12-03 20:00:0{i}.000|0|Info|lifecycle|{e}"))
        .collect::<Vec<_>>()
        .join("\n");
    let rows = parse(&input, "");
    assert_eq!(rows.len(), 2);
    assert!(rows[0].ended_at.is_none());
    assert_eq!(rows[0].arena.as_ref().unwrap().deaths, 2);
    assert!(rows[1].ended_at.is_some());
}
