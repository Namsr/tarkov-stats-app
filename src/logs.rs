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
    #[serde(skip)]
    pub metrics: Metrics,
    #[serde(skip)]
    pub estimated_end: Option<DateTime<Utc>>,
    pub reconnects: u32,
    pub fast_reconnects: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub in_party: Option<bool>,
    pub mode: Option<&'static str>,
    pub preparation: Option<i64>,
    pub network: Option<(f64, u32, u32)>,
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
        "end_of_line" | "endofline" | "endoftheline" | "end_of_the_line" | "end-of-the-line"
        | "end of the line" => "end-of-the-line",
        _ => return None,
    })
}

#[derive(Debug)]
enum Event {
    Start {
        map: &'static str,
        initial: bool,
        fast: bool,
        estimate: Option<DateTime<Utc>>,
        metrics: Metrics,
    },
    End,
}

type Record = (DateTime<Utc>, String, Event);

pub(crate) fn timestamp(line: &str) -> Option<DateTime<Utc>> {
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

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum LocalEvent {
    Start,
    End,
}

pub(crate) fn local_request(line: &str) -> Option<(DateTime<Utc>, LocalEvent)> {
    let (_, request) = line.split_once("|backend|---> Request ")?;
    let url = request
        .split_once("URL: ")?
        .1
        .trim_end()
        .strip_suffix('.')?;
    let event = if url.ends_with("/client/match/local/start") {
        LocalEvent::Start
    } else if url.ends_with("/client/match/local/end") {
        LocalEvent::End
    } else {
        return None;
    };
    Some((timestamp(line)?, event))
}

fn preset_map(msg: &str) -> Option<&'static str> {
    let name = msg
        .strip_prefix("scene preset path:maps/")?
        .split(['.', '/'])
        .next()?;
    match name.strip_suffix("_preset").unwrap_or(name) {
        "factory_day" | "factory_night" => Some("factory"),
        "shopping_mall" => Some("interchange"),
        name => map_name(name),
    }
}

#[cfg(test)]
fn application(contents: &str, records: &mut Vec<Record>) {
    application_with_local(contents, &[], records);
}

#[cfg(windows)]
pub(crate) fn has_local_end(app: &str, backend: &str, end: DateTime<Utc>) -> bool {
    let events: Vec<_> = backend.lines().filter_map(local_request).collect();
    let mut records = Vec::new();
    application_with_local(app, &events, &mut records);
    records
        .iter()
        .any(|(t, _, e)| *t == end && matches!(e, Event::End))
}

fn application_with_local(
    contents: &str,
    local: &[(DateTime<Utc>, LocalEvent)],
    records: &mut Vec<Record>,
) {
    application_with_queue(contents, local, &[], records)
}
fn queue_event(line: &str) -> Option<(DateTime<Utc>, bool)> {
    let party = if line
        .trim_end()
        .ends_with("|push-notifications|Got notification | GroupMatchStartGame")
    {
        true
    } else if let Some((_, request)) = line.split_once("|backend|---> Request ") {
        let url = request
            .split_once("URL: ")?
            .1
            .trim_end()
            .trim_end_matches('.');
        if url.ends_with("/client/match/join") {
            false
        } else if url.ends_with("/client/match/group/start_game") {
            true
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some((timestamp(line)?, party))
}
fn application_with_queue(
    contents: &str,
    local: &[(DateTime<Utc>, LocalEvent)],
    events: &[(DateTime<Utc>, bool)],
    records: &mut Vec<Record>,
) {
    let mut party = None;
    let mut previous = None;
    let mut preset = None;
    let mut server = false;
    let mut transit = None;
    let mut matched = false;
    let mut matched_at = None;
    let mut mode = None;
    let mut current = None;
    for line in contents.lines() {
        let Some((_, msg)) = line.split_once("|application|") else {
            continue;
        };
        let msg = msg.trim_start();
        // A map transition can start a new online raid without MatchingCompleted.
        // Consume one explicit destination only, never a normal reconnect.
        if msg.starts_with("Transit reconnect ") {
            transit = timestamp(line)
                .zip(field(msg, "location:").and_then(map_name))
                .filter(|_| {
                    field(msg, "status:") == Some("MatchWait")
                        && field(msg, "raidMode:") == Some("Online")
                });
            if transit.is_some() {
                current = None;
                matched = false;
                matched_at = None;
                party = None;
            }
            continue;
        }
        if msg.starts_with("MatchingCompleted:") {
            transit = None;
            matched = true;
            preset = None;
            server = false;
            matched_at = timestamp(line);
            // Never reuse a previous match or infer solo from a missing group event.
            party = matched_at.and_then(|m| {
                events
                    .iter()
                    .rev()
                    .find(|(t, _)| {
                        *t <= m
                            && previous.is_none_or(|prev| *t > prev)
                            && (m - *t).num_seconds() < 600
                    })
                    .map(|e| e.1)
            });
            previous = matched_at;
        }
        if let Some(value) = msg.strip_prefix("Session mode: ") {
            mode = match value.trim() {
                "Regular" => Some("Regular"),
                "Pve" | "PvE" | "PVE" => Some("Pve"),
                "PvpSeason" => Some("PvpSeason"),
                _ => None,
            };
        }
        if matched && msg.starts_with("scene preset path:maps/") {
            preset = preset_map(msg);
        }
        if msg.contains(" profileStatus") {
            if !msg.starts_with("TRACE-NetworkGameCreate ") {
                transit = None;
            }
            server = true;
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
            let destination = transit.take();
            if let Some((id, map, fast)) = current.take()
                && let Some(time) = timestamp(line)
            {
                records.push((
                    time,
                    id.to_ascii_uppercase(),
                    Event::Start {
                        map,
                        initial: !fast
                            && (matched
                                || destination.is_some_and(|(start, target)| {
                                    target == map
                                        && time >= start
                                        && time - start < chrono::Duration::hours(1)
                                })),
                        fast,
                        estimate: None,
                        metrics: Metrics {
                            in_party: party,
                            mode,
                            preparation: matched_at
                                .map(|t| (time - t).num_seconds())
                                .filter(|s| (0..3600).contains(s)),
                            network: None,
                        },
                    },
                ));
            } else if !server
                && mode == Some("Pve")
                && let (Some(map), Some(start), Some(time)) = (preset, matched_at, timestamp(line))
                && (0..3600).contains(&(time - start).num_seconds())
                && let Some(&(requested, LocalEvent::Start)) =
                    local.iter().rev().find(|(t, _)| *t <= time)
                && requested >= start
            {
                let key = format!("local/{map}/{}", requested.timestamp_millis());
                records.push((
                    time,
                    key.clone(),
                    Event::Start {
                        map,
                        initial: true,
                        fast: false,
                        estimate: None,
                        metrics: Metrics {
                            in_party: Some(false),
                            mode,
                            preparation: Some((time - start).num_seconds()),
                            network: None,
                        },
                    },
                ));
                if let Some(&(end, LocalEvent::End)) = local.iter().find(|(t, _)| *t > time) {
                    records.push((end, key, Event::End));
                }
            }
            matched = false;
            matched_at = None;
        }
    }
}

// A disconnect alone can mean a timeout or a reconnect. Only use
// a complete client-initiated shutdown around one start in this game session.
fn network_estimates(contents: &str, records: &mut [Record]) {
    let mut connection = None;
    let mut shutdown = None;
    let mut clean = false;
    for line in contents.lines() {
        let Some((_, msg)) = line.split_once("|network-connection|") else {
            continue;
        };
        let Some((kind, rest)) = msg.split_once(" (address: ") else {
            continue;
        };
        let address = rest.split([',', ')']).next().unwrap_or_default();
        if kind == "Connect" {
            connection = timestamp(line).map(|time| (time, address));
            shutdown = None;
            clean = false;
            continue;
        }
        let Some((begin, peer)) = connection else {
            continue;
        };
        if peer != address || peer.is_empty() {
            continue;
        }
        match kind {
            "Disconnect" => shutdown = timestamp(line),
            "Enter to the 'Disconnected' state" => {
                clean = shutdown.is_some() && rest.ends_with(", reason: 0)");
            }
            "Statistics" => {
                connection = None;
                let (Some(stop), Some(end)) = (shutdown, timestamp(line)) else {
                    continue;
                };
                if !clean || end < stop || (end - stop).num_milliseconds() > 2000 {
                    continue;
                }
                let mut candidates = records.iter_mut().filter(|(t, _, event)| {
                    matches!(event, Event::Start { .. }) && begin <= *t && *t < stop
                });
                if let Some((
                    _,
                    _,
                    Event::Start {
                        estimate, metrics, ..
                    },
                )) = candidates.next()
                    && candidates.next().is_none()
                {
                    *estimate = Some(end);
                    let value = |key: &str| {
                        rest.split_once(key)
                            .map(|(_, v)| v.split([',', ')']).next().unwrap_or("").trim())
                    };
                    if let (Some(rtt), Some(sent), Some(received)) = (
                        value("rtt:")
                            .and_then(|v| v.parse::<f64>().ok())
                            .filter(|r| r.is_finite() && *r >= 0.),
                        value("sent:").and_then(|v| v.parse().ok()),
                        value("received:").and_then(|v| v.parse().ok()),
                    ) {
                        metrics.network = Some((rtt, sent, received));
                    }
                }
            }
            _ => {}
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
    scan_since(root, crate::IMPORT_START.get().copied())
}

pub(crate) fn old_file(path: &Path, since: Option<DateTime<Utc>>) -> bool {
    since.is_some_and(|start| {
        path.metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| DateTime::<Utc>::from(t) < start)
    })
}
fn scan_since(root: &Path, since: Option<DateTime<Utc>>) -> io::Result<Vec<Raid>> {
    let mut records = Vec::new();
    for dir in fs::read_dir(root)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() || !dir.file_name().to_string_lossy().starts_with("log_") {
            continue;
        }
        let mut files = fs::read_dir(dir.path())?.collect::<io::Result<Vec<_>>>()?;
        files.sort_by_key(|file| file.file_name());
        let mut apps = String::new();
        let mut network = String::new();
        let mut backend = Vec::new();
        let mut queue = Vec::new();
        for file in files {
            if !file.file_type()?.is_file() {
                continue;
            }
            let name = file.file_name();
            let name = name.to_string_lossy();
            let family = name.rsplit(' ').next().unwrap_or(&name);
            if !family.ends_with(".log") || old_file(&file.path(), since) {
                continue;
            }
            if family.starts_with("application_") {
                let contents = fs::read(file.path())?;
                apps.push_str(&String::from_utf8_lossy(&contents));
                apps.push('\n');
            } else if family.starts_with("backend_") {
                backend.push(file.path());
            } else if family.starts_with("network-connection_") {
                // Optional evidence only.
                if let Ok(bytes) = fs::read(file.path()) {
                    network.push_str(&String::from_utf8_lossy(&bytes));
                    network.push('\n');
                }
            } else if family.starts_with("push-notifications_") {
                let contents = fs::read(file.path())?;
                let contents_text = String::from_utf8_lossy(&contents);
                queue.extend(contents_text.lines().filter_map(queue_event));
                notifications(&contents_text, &mut records);
            }
        }
        let first = records.len();
        let mut local = Vec::new();
        for path in backend {
            if let Ok(bytes) = fs::read(path) {
                for line in String::from_utf8_lossy(&bytes)
                    .lines()
                    .filter(|l| l.contains("/client/match/"))
                {
                    local.extend(local_request(line));
                    queue.extend(queue_event(line));
                }
            }
        }
        local.sort_by_key(|e| e.0);
        queue.sort_by_key(|e| e.0);
        application_with_queue(&apps, &local, &queue, &mut records);
        network_estimates(&network, &mut records[first..]);
    }
    // A session started before installation may still contain later raids.
    // Assemble first to avoid turning the reconnect of an older raid into a new one.
    let mut raids = assemble(records);
    if let Some(start) = since {
        raids.retain(|r| r.started_at >= start);
    }
    Ok(raids)
}

fn assemble(mut records: Vec<Record>) -> Vec<Raid> {
    records.sort_by_key(|record| record.0);
    let mut raids: Vec<Raid> = Vec::new();
    let mut active = BTreeMap::<String, (usize, DateTime<Utc>)>::new();
    for (time, key, event) in records {
        match event {
            Event::Start {
                map,
                initial: true,
                estimate,
                metrics,
                ..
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
                    metrics,
                    ended_at: None,
                    estimated_end: estimate.filter(|end| (*end - time).num_hours() < 3),
                    reconnects: 0,
                    fast_reconnects: 0,
                });
            }
            Event::Start {
                map,
                initial: false,
                fast,
                estimate,
                metrics,
            } => {
                if let Some((index, last)) = active.get_mut(&key)
                    && *last < time
                    && (time - raids[*index].started_at).num_hours() < 3
                    && raids[*index].ended_at.is_none()
                    && raids[*index].map == map
                {
                    *last = time;
                    raids[*index].metrics.network = metrics.network;
                    raids[*index].estimated_end =
                        estimate.filter(|end| (*end - raids[*index].started_at).num_hours() < 3);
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
                    raids[*index].estimated_end = None;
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
    fn local_then_server_pve() {
        let app = "2026-12-29 01:11:08.852|1|Info|application|Session mode: Pve
2026-12-29 01:11:35.320|1|Info|application|MatchingCompleted:0
2026-12-29 01:11:36.583|1|Info|application|scene preset path:maps/factory_day_preset.bundle
2026-12-29 01:12:16.983|1|Info|application|GameStarted:29
2026-12-29 01:14:22.349|1|Info|application|MatchingCompleted:0
2026-12-29 01:14:23.776|1|Info|application|scene preset path:maps/woods_preset.bundle
2026-12-29 01:14:36.100|1|Info|application|TRACE-NetworkGameCreate profileStatus : Location: Woods, shortId: 'DEMO01'
2026-12-29 01:14:58.828|1|Info|application|GameStarted:1";
        let backend="2026-12-29 01:11:52.250|1|Info|backend|---> Request HTTPS, id [78]: URL: https://example.test/client/match/local/start.
2026-12-29 01:11:52.756|1|Info|backend|<--- Response HTTPS, id [78]: URL: https://example.test/client/match/local/start,
2026-12-29 01:13:41.831|1|Info|backend|---> Request HTTPS, id [85]: URL: https://example.test/v2/client/match/local/end.
2026-12-29 01:13:42.455|1|Info|backend|<--- Response HTTPS, id [85]: URL: https://example.test/v2/client/match/local/end,";
        let events: Vec<_> = backend.lines().filter_map(local_request).collect();
        assert_eq!(events.len(), 2);
        let parse = |text: &str, ev: &[_]| {
            let mut records = vec![];
            application_with_local(text, ev, &mut records);
            assemble(records)
        };
        let raids = parse(app, &events);
        assert_eq!(raids.len(), 2);
        assert_eq!(raids[0].map, "factory");
        assert_eq!(raids[0].ended_at, Some(events[1].0));
        assert_eq!(raids[1].map, "woods");
        assert!(raids[1].ended_at.is_none());
        assert!(raids.iter().all(|r| r.metrics.mode == Some("Pve")));
        assert_eq!(parse(app, &[])[0].id, raids[1].id);
        assert_eq!(parse(app, &events[..1])[0].id, raids[0].id);
        assert_eq!(parse(&app.replace("Pve", "PvpSeason"), &events).len(), 1);
    }

    #[test]
    fn only_a_clean_matching_connection_can_estimate_an_end() {
        let start = timestamp("2026-12-04 10:01:00.000|").unwrap();
        let log = "2026-12-04 10:00:00.000|1|Info|network-connection|Connect (address: demo)
2026-12-04 10:04:00.000|1|Info|network-connection|Disconnect (address: demo)
2026-12-04 10:04:00.000|1|Info|network-connection|Enter to the 'Disconnected' state (address: demo, reason: 0)
2026-12-04 10:04:00.001|1|Info|network-connection|Statistics (address: demo, rtt: 16.25, sent: 100, received: 256)";
        let record = || {
            (
                start,
                "DEMO01".into(),
                Event::Start {
                    map: "labs",
                    initial: true,
                    fast: false,
                    estimate: None,
                    metrics: Metrics::default(),
                },
            )
        };
        let mut records = vec![record()];
        network_estimates(log, &mut records);
        let raid = assemble(records).remove(0);
        assert!(raid.ended_at.is_none());
        assert_eq!(raid.metrics.network, Some((16.25, 100, 256)));
        assert_eq!(
            (raid.estimated_end.unwrap() - start).num_milliseconds(),
            180001
        );
        for bad in [
            log.replace("reason: 0", "reason: 2"),
            log.replace("|Disconnect", "|Receive disconnect"),
            log.replace("demo, rtt", "other, rtt"),
            log.replace("10:04:00.001", "10:05:00.001"),
        ] {
            let mut records = vec![record()];
            network_estimates(&bad, &mut records);
            assert!(assemble(records)[0].estimated_end.is_none());
        }
        let mut records = vec![record(), record()];
        network_estimates(log, &mut records);
        assert!(assemble(records)[0].estimated_end.is_none());
    }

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

#[test]
fn end_of_line_preset_and_network_name() {
    assert_eq!(
        preset_map("scene preset path:maps/end_of_line_preset.bundle"),
        Some("end-of-the-line")
    );
    assert_eq!(map_name("EndOfLine"), Some("end-of-the-line"));
}

#[test]
fn party_is_bound_to_matching_and_not_inferred_from_invites() {
    let app = "2026-12-04 10:00:00.000|1|Info|application|MatchingCompleted:1\n2026-12-04 10:00:01.000|1|Info|application|TRACE-NetworkGameCreate profileStatus : Location: TarkovStreets, shortId: 'DEMO01'\n2026-12-04 10:01:00.000|1|Info|application|GameStarted:1";
    for (t, line, want) in [
        (
            "09:59",
            "push-notifications|Got notification | GroupMatchStartGame",
            Some(true),
        ),
        (
            "09:59",
            "backend|---> Request URL: https://test/client/match/join.",
            Some(false),
        ),
        (
            "09:59",
            "push-notifications|Got notification | GroupMatchInviteAccept",
            None,
        ),
        (
            "09:01",
            "push-notifications|Got notification | GroupMatchStartGame",
            None,
        ),
    ] {
        let mut records = vec![];
        let q = queue_event(&format!("2026-12-04 {t}:00.000|1|Info|{line}"))
            .into_iter()
            .collect::<Vec<_>>();
        application_with_queue(app, &[], &q, &mut records);
        assert_eq!(assemble(records)[0].metrics.in_party, want);
    }
}

#[test]
#[ignore = "uses a local game log directory"]
fn party_sample() {
    let entries = scan(Path::new(&std::env::var("EFT_SAMPLE_LOGS").unwrap())).unwrap();
    for value in [Some(true), Some(false), None] {
        println!(
            "in_party {:?}: {}",
            value,
            entries
                .iter()
                .filter(|r| r.metrics.in_party == value)
                .count()
        );
    }
}

#[test]
fn fresh_scan_skips_old_files_and_filters_an_active_session() {
    let path = std::env::temp_dir().join(format!(
        "tarkov-since-{}-{}",
        std::process::id(),
        Utc::now().timestamp_micros()
    ));
    let folder = path.join("log_test");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("application_000.log");
    let session = |id: &str, hour: u32| {
        format!(
            "2025-01-03 {hour}:00:00.000|1|Info|application|MatchingCompleted:1\n2025-01-03 {hour}:00:01.000|1|Info|application|TRACE-NetworkGameCreate profileStatus : Location: TarkovStreets, shortId: '{id}'\n2025-01-03 {hour}:01:00.000|1|Info|application|GameStarted:1\n"
        )
    };
    let input = session("DEMO01", 10) + &session("DEMO02", 12);
    fs::write(&file, &input).unwrap();
    let additional = [
        (
            "push-notifications_000.log",
            b"2025-01-03 10:00:00.000|1|Info|fixture|not a notification\n".as_slice(),
        ),
        (
            "backend_000.log",
            b"2025-01-03 10:00:00.000|1|Info|fixture|not a match request\n".as_slice(),
        ),
        (
            "network-connection_000.log",
            b"2025-01-03 10:00:00.000|1|Info|fixture|not a connection\n".as_slice(),
        ),
        ("other.txt", b"unrelated test fixture".as_slice()),
    ];
    for (name, bytes) in &additional {
        fs::write(folder.join(name), bytes).unwrap();
    }
    let start = timestamp("2025-01-03 11:00:00.000|").unwrap();
    let all = scan_since(&path, None).unwrap();
    let recent = scan_since(&path, Some(start)).unwrap();
    let skipped = scan_since(&path, Some(Utc::now() + chrono::Duration::days(1))).unwrap();

    // Exercise the real monitor with old files (older than every former
    // retention setting), as well as repeat imports. No game/registry changes.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
    let mut inputs = vec![file.clone()];
    inputs.extend(additional.iter().map(|(name, _)| folder.join(name)));
    let times: Vec<_> = inputs
        .iter()
        .map(|p| {
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old)
                .unwrap();
            fs::metadata(p).unwrap().modified().unwrap()
        })
        .collect();
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(crate::SCHEMA).unwrap();
    let app = std::sync::Arc::new(std::sync::Mutex::new(crate::App {
        arena: Vec::new(),
        db,
        demo: true,
        state: "loading",
        sync: "off",
    }));
    for _ in 0..3 {
        crate::tick(&app, Some(&path));
        let state = app.lock().unwrap();
        assert_eq!(state.state, "ready");
        assert_eq!(crate::rows(&state.db, false).unwrap().len(), 2);
        assert_eq!(fs::read(&file).unwrap(), input.as_bytes());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1 + additional.len());
        for (name, bytes) in &additional {
            assert_eq!(fs::read(folder.join(name)).unwrap(), *bytes);
        }
        for (p, time) in inputs.iter().zip(&times) {
            assert_eq!(fs::metadata(p).unwrap().modified().unwrap(), *time);
        }
    }
    for (name, _) in &additional {
        fs::remove_file(folder.join(name)).unwrap();
    }
    fs::remove_file(file).unwrap();
    fs::remove_dir(folder).unwrap();
    fs::remove_dir(path).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(recent.len(), 1);
    assert!(recent[0].started_at >= start);
    assert!(skipped.is_empty());
}

#[test]
fn transit_needs_matching_destination_and_a_fresh_create() {
    let source = "2026-12-01 10:00:00.000|1|Info|application|Transit reconnect status:MatchWait raidMode:Online location:Labyrinth settingsLocal:False
2026-12-01 10:08:00.000|1|Info|application|TRACE-NetworkGameCreate profileStatus: Location: Labyrinth, shortId: DEMO09
2026-12-01 10:09:00.000|1|Info|application|GameStarted:1";
    for (input, expected) in [
        (source.to_owned(), 1),
        (
            source.replace("location:Labyrinth", "location:Shoreline"),
            0,
        ),
        (
            source.replace("NetworkGameCreate", "NetworkGameReconnect"),
            0,
        ),
        (source.replace("10:09:00", "11:09:00"), 0),
        (source.replace("NetworkGameCreate", "Diagnostic"), 0),
        (source.replace("Online", "Offline"), 0),
        (source.replace("MatchWait", "Other"), 0),
        (source.replace("10:09:00", "11:00:00"), 0),
        (source.replace("10:09:00", "09:59:59"), 0),
    ] {
        let mut records = vec![];
        application_with_queue(&input, &[], &[], &mut records);
        let raids = assemble(records);
        assert_eq!(raids.len(), expected);
        if expected > 0 {
            assert_eq!(raids[0].map, "labyrinth");
            assert_eq!(raids[0].metrics.in_party, None);
        }
    }
}

#[test]
fn invalid_transit_does_not_cancel_a_normal_start() {
    let source = "2026-12-01 10:00:00.000|1|Info|application|MatchingCompleted:1
2026-12-01 10:00:01.000|1|Info|application|TRACE-NetworkGameCreate profileStatus: Location: Woods, shortId: DEMO09
2026-12-01 10:00:02.000|1|Info|application|Transit reconnect status:Other raidMode:Online location:Labyrinth
2026-12-01 10:00:03.000|1|Info|application|GameStarted:1";
    let mut records = vec![];
    application_with_queue(source, &[], &[], &mut records);
    let raids = assemble(records);
    assert_eq!(raids.len(), 1);
    assert_eq!(raids[0].map, "woods");
    assert_eq!(raids[0].metrics.preparation, Some(3));
}
