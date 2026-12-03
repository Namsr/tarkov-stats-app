use std::{collections::BTreeMap, fs, io, path::Path};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize)]
pub struct Raid {
    pub id: String,
    pub map: &'static str,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub reconnects: u32,
    pub fast_reconnects: u32,
}

pub fn map_name(value: &str) -> Option<&'static str> {
    Some(match value.to_ascii_lowercase().as_str() {
        "tarkovstreets" | "city" => "streets",
        "bigmap" | "customs" => "customs",
        "woods" => "woods",
        "factory4_day" | "factory4_night" => "factory",
        "interchange" => "interchange",
        "shoreline" => "shoreline",
        "rezervbase" | "rezerv_base" => "reserve",
        "lighthouse" => "lighthouse",
        "sandbox" | "sandbox_high" => "ground-zero",
        "laboratory" => "labs",
        "labyrinth" => "labyrinth",
        "terminal" => "terminal",
        "icebreaker" => "icebreaker",
        _ => return None,
    })
}

#[derive(Debug)]
enum Event {
    Start {
        map: &'static str,
        initial: bool,
        fast: bool,
    },
    End,
}

type Record = (DateTime<Utc>, String, Event);

fn timestamp(line: &str) -> Option<DateTime<Utc>> {
    let (value, _) = line.split_once('|')?;
    if let Ok(date) = DateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f %:z") {
        return Some(date.with_timezone(&Utc));
    }
    let date = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f").ok()?;
    Local
        .from_local_datetime(&date)
        .single()
        .map(|value| value.to_utc())
}

fn field<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let value = line
        .split_once(label)?
        .1
        .trim_start()
        .trim_start_matches(['\'', '"']);
    let value = value
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()?;
    (!value.is_empty()).then_some(value)
}

fn short_id(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|c| c.is_ascii_alphanumeric())
}

fn application(contents: &str, records: &mut Vec<Record>) {
    let mut matched = false;
    let mut current = None;
    for line in contents.lines() {
        let Some((_, msg)) = line.split_once("|application|") else {
            continue;
        };
        let msg = msg.trim_start();
        if msg.starts_with("MatchingCompleted:") {
            matched = true;
        }
        if msg.contains(" profileStatus") {
            current = None;
            if let Some(id) = field(msg, "shortId:").filter(|id| short_id(id))
                && let Some(map) = field(msg, "Location:")
                    .or_else(|| field(msg, "location:"))
                    .and_then(map_name)
            {
                current = Some((id, map, msg.contains("NetworkGameReconnect")));
            }
        }
        if msg.starts_with("GameStarted:") {
            if let Some((id, map, fast)) = current.take()
                && let Some(time) = timestamp(line)
            {
                records.push((
                    time,
                    id.to_ascii_uppercase(),
                    Event::Start {
                        map,
                        initial: matched && !fast,
                        fast,
                    },
                ));
            }
            matched = false;
        }
    }
}

fn notifications(contents: &str, records: &mut Vec<Record>) {
    let mut remaining = contents;
    while let Some((line, rest)) = remaining.split_once('\n') {
        remaining = rest;
        if !line.ends_with("UserMatchOver") && !line.trim_end().ends_with("UserMatchOver") {
            continue;
        }
        let Some(time) = timestamp(line) else {
            continue;
        };
        let Some(Ok(value)) = serde_json::Deserializer::from_str(rest.trim_start())
            .into_iter::<serde_json::Value>()
            .next()
        else {
            continue;
        };
        if let Some(id) = value
            .get("shortId")
            .and_then(|v| v.as_str())
            .filter(|id| short_id(id))
            && value.get("type").and_then(|v| v.as_str()) == Some("userMatchOver")
        {
            records.push((time, id.to_ascii_uppercase(), Event::End));
        }
    }
}

pub fn scan(root: &Path) -> io::Result<Vec<Raid>> {
    let mut records = Vec::new();
    for dir in fs::read_dir(root)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() || !dir.file_name().to_string_lossy().starts_with("log_") {
            continue;
        }
        let mut files = fs::read_dir(dir.path())?.collect::<io::Result<Vec<_>>>()?;
        files.sort_by_key(|file| file.file_name());
        let mut apps = String::new();
        for file in files {
            if !file.file_type()?.is_file() {
                continue;
            }
            let name = file.file_name();
            let name = name.to_string_lossy();
            let family = name.rsplit(' ').next().unwrap_or(&name);
            if !family.ends_with(".log") {
                continue;
            }
            if family.starts_with("application_") {
                apps.push_str(&String::from_utf8_lossy(&fs::read(file.path())?));
                apps.push('\n');
            } else if family.starts_with("push-notifications_") {
                notifications(
                    &String::from_utf8_lossy(&fs::read(file.path())?),
                    &mut records,
                );
            }
        }
        application(&apps, &mut records);
    }
    Ok(assemble(records))
}

fn assemble(mut records: Vec<Record>) -> Vec<Raid> {
    records.sort_by_key(|record| record.0);
    let mut raids: Vec<Raid> = Vec::new();
    let mut active = BTreeMap::<String, (usize, DateTime<Utc>)>::new();
    for (time, key, event) in records {
        match event {
            Event::Start {
                map, initial: true, ..
            } => {
                if active.get(&key).is_some_and(|(_, last)| *last == time) {
                    continue;
                }
                let id = format!(
                    "{:x}",
                    Sha256::digest(format!("{key}/{}", time.timestamp_millis()))
                );
                active.insert(key, (raids.len(), time));
                raids.push(Raid {
                    id,
                    map,
                    started_at: time,
                    ended_at: None,
                    reconnects: 0,
                    fast_reconnects: 0,
                });
            }
            Event::Start {
                map,
                initial: false,
                fast,
            } => {
                if let Some((index, last)) = active.get_mut(&key)
                    && *last < time
                    && (time - raids[*index].started_at).num_hours() < 3
                    && raids[*index].ended_at.is_none()
                    && raids[*index].map == map
                {
                    *last = time;
                    raids[*index].reconnects += 1;
                    raids[*index].fast_reconnects += u32::from(fast);
                }
            }
            Event::End => {
                if let Some((index, _)) = active.get(&key)
                    && raids[*index].ended_at.is_none()
                    && (time - raids[*index].started_at).num_hours() < 3
                {
                    raids[*index].ended_at = Some(time);
                }
            }
        }
    }
    raids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_reconnects_across_sessions_are_one_raid() {
        let mut records = vec![];
        application(
            "2026-12-04 10:00:00.000|1|Info|application|MatchingCompleted:1\n\
             2026-12-04 10:00:01.000|1|Info|application|TRACE-NetworkGameCreate profileStatus : Location: TarkovStreets, shortId: 'DEMO01'\n\
             2026-12-04 10:01:00.000|1|Info|application|GameStarted:1",
            &mut records,
        );
        application(
            "2026-12-04 10:05:01.000|1|Info|application|TRACE-NetworkGameCreate profileStatus : Location: TarkovStreets, shortId: 'DEMO01'\n\
             2026-12-04 10:06:00.000|1|Info|application|GameStarted:1\n\
             2026-12-04 10:07:01.000|1|Info|application|TRACE-NetworkGameReconnect profileStatus : Location: TarkovStreets, shortId: 'DEMO01'\n\
             2026-12-04 10:08:00.000|1|Info|application|GameStarted:1",
            &mut records,
        );
        let end = "2026-12-04 10:09:00.000|1|Info|push-notifications| notification | UserMatchOver\n{\n\"type\":\"userMatchOver\",\"shortId\":\"DEMO01\",\"profileToken\":\"SYNTHETIC_SECRET\"\n}\n";
        notifications(end, &mut records);
        notifications(end, &mut records);
        let raids = assemble(records);
        assert_eq!(raids.len(), 1);
        assert_eq!((raids[0].reconnects, raids[0].fast_reconnects), (2, 1));
        assert!(raids[0].ended_at.is_some());
        let payload = serde_json::to_string(&raids[0]).unwrap();
        assert!(!payload.contains("SYNTHETIC_SECRET"));
        assert!(!payload.contains("DEMO01"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&payload)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            6
        );
    }
}
