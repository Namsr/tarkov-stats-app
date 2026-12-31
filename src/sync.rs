use crate::{RaidRow, Shared, TOKEN_ENV, windows};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
const BASE: &str = "https://tarkovstats.ru/api/app/v2";
const VERSION: u32 = 2;
#[repr(C)]
struct Blob {
    size: u32,
    ptr: *mut u8,
}
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        desc: *const u16,
        entropy: *const Blob,
        res: *mut core::ffi::c_void,
        prompt: *mut core::ffi::c_void,
        flags: u32,
        out: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        desc: *mut *mut u16,
        entropy: *const Blob,
        res: *mut core::ffi::c_void,
        prompt: *mut core::ffi::c_void,
        flags: u32,
        out: *mut Blob,
    ) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(alg: *mut core::ffi::c_void, out: *mut u8, size: u32, flags: u32) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(h: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}
pub(crate) fn random(out: &mut [u8]) -> io::Result<()> {
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), out.as_mut_ptr(), out.len() as u32, 2) } == 0
    {
        Ok(())
    } else {
        Err(io::Error::other("random"))
    }
}
pub(crate) fn crypt(bytes: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = Blob {
        size: bytes.len() as u32,
        ptr: bytes.as_ptr() as *mut u8,
    };
    let mut out = Blob {
        size: 0,
        ptr: std::ptr::null_mut(),
    };
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
                &mut out,
            )
        }
    };
    if ok == 0 || out.ptr.is_null() {
        return Err(io::Error::other("protected credential"));
    }
    let data = unsafe {
        let data = std::slice::from_raw_parts(out.ptr, out.size as usize).to_vec();
        std::ptr::write_bytes(out.ptr, 0, out.size as usize);
        LocalFree(out.ptr.cast());
        data
    };
    Ok(data)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
const SHARE_TABLES: [&str; 8] = [
    "raids",
    "raid_screen",
    "raid_combat",
    "network_ends",
    "outcomes",
    "raid_metrics",
    "raid_party",
    "excluded_raids",
];
const SHARE_EVENTS: [(&str, &str); 3] = [("INSERT", "NEW"), ("UPDATE", "NEW"), ("DELETE", "OLD")];

pub(crate) fn initialize(db: &Connection) -> rusqlite::Result<()> {
    if windows::APP_SERVICES_ENABLED {
        schema(db)
    } else {
        // Old installations have persistent triggers even though this release
        // does not send anything. Remove only our change-tracking triggers, not
        // queued rows, credentials, or the user's journal. Run before workers.
        let tx = db.unchecked_transaction()?;
        for table in SHARE_TABLES {
            for (event, _) in SHARE_EVENTS {
                tx.execute_batch(&format!("DROP TRIGGER IF EXISTS share_{table}_{event};"))?;
            }
        }
        tx.commit()
    }
}

pub(crate) fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS share_changed(id TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS share_v2(singleton INTEGER PRIMARY KEY CHECK(singleton=1),cutoff INTEGER NOT NULL,credential BLOB NOT NULL,registered INTEGER NOT NULL DEFAULT 0); CREATE TABLE IF NOT EXISTS share_outbox(id TEXT PRIMARY KEY,revision INTEGER NOT NULL,payload TEXT NOT NULL,digest TEXT NOT NULL,acked INTEGER NOT NULL DEFAULT 0,poison INTEGER NOT NULL DEFAULT 0);")?;
    reduce_legacy_queue(db)?;
    for table in SHARE_TABLES {
        for (event, reference) in SHARE_EVENTS {
            db.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS share_{table}_{event} AFTER {event} ON {table} BEGIN INSERT INTO share_changed(id) VALUES ({reference}.id) ON CONFLICT(id) DO NOTHING; END;"))?;
        }
    }
    Ok(())
}
// A previously consented, unsent snapshot must not reintroduce retired fields.
// Reduce only the queued copy, never pull newer local data across a consent boundary.
fn reduce_legacy_queue(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    {
        let mut query=tx.prepare("SELECT id,payload FROM share_outbox WHERE revision>acked AND payload<>'' AND json_valid(payload) AND json_type(payload,'$.quality') IS NULL")?;
        let rows = query
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let Ok(mut v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(start) = v["started_at"].as_i64() else {
                continue;
            };
            let mut duration = None;
            for (i, key) in ["screen_seconds", "seconds", "ended_at", "estimated_end"]
                .into_iter()
                .enumerate()
            {
                let n = if i == 1 {
                    v["stats"][key].as_i64()
                } else {
                    v[key].as_i64()
                };
                if let Some(seconds) = n
                    .and_then(|n| {
                        if i < 2 {
                            Some(n)
                        } else {
                            n.checked_sub(start).filter(|n| *n >= 0).map(|n| n / 1000)
                        }
                    })
                    .filter(|n| (0..=86400).contains(n))
                {
                    duration = Some((i + 1, seconds));
                    break;
                }
            }
            let Some(obj) = v.as_object_mut() else {
                continue;
            };
            obj.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "id" | "map" | "mode" | "in_party" | "role" | "stats" | "outcome"
                )
            });
            v["started_at"] = json!(start.div_euclid(60000) * 60000);
            // No version or capture metadata was recorded by these clients.
            v["quality"] = json!({"schema":1,"app":[0,0,0],"duration_source":duration.map_or(0,|p|p.0),"duration_seconds":duration.map(|p|p.1),"capture":null});
            if let Some(stats) = v.get_mut("stats").and_then(Value::as_object_mut) {
                stats.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "kills"
                            | "shots"
                            | "hits"
                            | "damage"
                            | "armor_damage"
                            | "accuracy_bp"
                            | "fatal_hits"
                            | "meters"
                            | "xp"
                            | "xp_parts"
                            | "pmc_level"
                            | "headshots"
                            | "fatal_hit"
                            | "victims"
                            | "details"
                    )
                });
                if let Some(parts) = stats.get_mut("xp_parts").and_then(Value::as_object_mut) {
                    parts.retain(|k, _| k == "combat");
                }
                if let Some(rows) = stats.get_mut("details").and_then(Value::as_array_mut) {
                    for d in rows.iter_mut().filter_map(Value::as_object_mut) {
                        d.retain(|k, _| {
                            matches!(k.as_str(), "index" | "weapon" | "hit" | "distance_dm")
                        });
                    }
                }
            }
            let payload = v.to_string();
            let digest = hex(&Sha256::digest(payload.as_bytes()));
            tx.execute("UPDATE share_outbox SET revision=revision+1,poison=0,payload=?1,digest=?2 WHERE id=?3",params![payload,digest,id])?;
        }
    }
    tx.commit()
}
fn credential(db: &Connection) -> Option<Vec<u8>> {
    let b: Vec<u8> = db
        .query_row(
            "SELECT credential FROM share_v2 WHERE singleton=1",
            [],
            |r| r.get(0),
        )
        .ok()?;
    let clear = crypt(&b, false).ok()?;
    (clear.len() == 80).then_some(clear)
}
fn token(key: &[u8]) -> String {
    format!("{}.{}", hex(&key[..16]), hex(&key[16..48]))
}
pub fn enable(shared: &Shared) -> bool {
    if !windows::APP_SERVICES_ENABLED {
        return false;
    }
    let Ok(app) = shared.lock() else { return false };
    if app.demo {
        return false;
    }
    let cutoff = Utc::now().timestamp_millis();
    let result = if credential(&app.db).is_some() {
        app.db
            .execute("UPDATE share_v2 SET cutoff=? WHERE singleton=1", [cutoff])
    } else {
        // Fail closed on an unreadable existing credential rather than silently changing identity.
        if app
            .db
            .query_row("SELECT count(*) FROM share_v2", [], |r| r.get::<_, i64>(0))
            .unwrap_or(1)
            != 0
        {
            return false;
        }
        let mut key = [0u8; 80];
        if random(&mut key).is_err() {
            return false;
        }
        let Ok(blob) = crypt(&key, true) else {
            return false;
        };
        key.fill(0);
        app.db.execute(
            "INSERT INTO share_v2(singleton,cutoff,credential) VALUES(1,?,?)",
            params![cutoff, blob],
        )
    };
    result.is_ok()
        && app.db.execute("DELETE FROM share_changed", []).is_ok()
        && windows::save_sync(true)
}
pub fn disable(_shared: &Shared) -> bool {
    if !windows::APP_SERVICES_ENABLED {
        return false;
    }
    windows::save_sync(false)
}
fn ms(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|x| x.timestamp_millis())
}
fn one<'a>(s: Option<&'a str>, allowed: &[&str]) -> Option<&'a str> {
    s.filter(|s| allowed.contains(s))
}
fn hit(s: Option<&str>) -> Option<&str> {
    one(
        s,
        &[
            "eyes",
            "neck",
            "head_neck",
            "thorax_neck",
            "throat",
            "head_throat",
            "thorax_throat",
            "body",
            "top",
            "jaw",
            "ears",
            "nape",
            "face",
            "head",
            "groin",
            "buttocks",
            "thorax_back",
            "stomach_back",
            "thorax_front",
            "stomach_front",
            "thorax_left",
            "stomach_left",
            "thorax_right",
            "stomach_right",
            "thorax",
            "stomach",
            "left_arm",
            "right_arm",
            "left_leg",
            "right_leg",
            "arm",
            "leg",
            "left_pit",
            "right_pit",
            "pit",
        ],
    )
}
fn weapon(s: Option<&str>) -> Option<String> {
    let code = s?.trim().to_ascii_uppercase();
    let code = match code.as_str() {
        "М4А1" | "M4А1" | "М4A1" => "M4A1".to_owned(),
        "М9А3" | "M9А3" | "М9A3" => "M9A3".to_owned(),
        "Мосина Снайперская" | "МОСИНА СНАЙПЕРСКАЯ" | "MOSIN (SNIPER)" => {
            "MOSIN SNIPER".to_owned()
        }
        _ => code,
    };
    include_str!("telemetry_weapons_v1.txt")
        .lines()
        .any(|allowed| allowed == code)
        .then_some(code)
}

fn payload(r: &RaidRow, key: &[u8]) -> Option<Value> {
    let start = ms(&r.started_at)?;
    let mut hasher = Sha256::new();
    hasher.update(b"tarkov-app-raid-v2\0");
    hasher.update(&key[48..80]);
    hasher.update(r.id.as_bytes());
    const FACTIONS: &[&str] = &[
        "USEC",
        "BEAR",
        "SCAV",
        "PMC",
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
        "UNKNOWN",
        "RUAF",
        "SMUGGLER",
    ];
    let stats = r.combat.as_ref().map(|s| {
        let mut counts = std::collections::BTreeMap::new();
        for f in &s.victims {
            let code = one(Some(f), FACTIONS).unwrap_or("UNKNOWN");
            *counts.entry(code).or_insert(0u32) += 1;
        }
        let victims = counts
            .into_iter()
            .map(|(faction, count)| json!({"faction":faction,"count":count}))
            .collect::<Vec<_>>();
        let details = s
            .details
            .iter()
            .take(100)
            .map(|d| {
                let distance = d
                    .distance
                    .as_ref()
                    .and_then(|x| x.replace(',', ".").parse::<f64>().ok())
                    .filter(|x| x.is_finite() && *x >= 0.0 && *x <= 10000.0)
                    .map(|x| (x * 10.0).round() as u32);
                json!({"index":d.index,"weapon":weapon(d.weapon.as_deref()),
                "hit":hit(d.hit.as_deref()),"distance_dm":distance,
                "faction":one(d.faction.as_deref(),FACTIONS)})
            })
            .collect::<Vec<_>>();
        let mut stats = json!({"kills":s.kills,"shots":s.shots,"hits":s.hits,"damage":s.damage,
            "meters":s.meters,"xp":s.xp,"headshots":s.headshots,
            "fatal_hit":hit(s.fatal_hit.as_deref()),"victims":victims,"details":details});
        if r.role.as_deref() == Some("pmc")
            && let Some(level) = s.pmc_level.filter(|v| (1..=99).contains(v))
        {
            stats["pmc_level"] = json!(level);
        }
        if let Some(value) = s.xp_parts.get("combat").filter(|&&v| v <= 999999) {
            stats["xp_parts"] = json!({"combat":value});
        }
        for (key, value, max) in [
            ("armor_damage", s.armor_damage, 100000),
            ("fatal_hits", s.fatal_hits, 1000),
            ("accuracy_bp", s.accuracy_bp, 10000),
        ] {
            if let Some(v) = value.filter(|v| *v <= max) {
                stats[key] = json!(v);
            }
        }
        stats
    });
    let capture = r.combat.as_ref().and_then(|s| {
        let c = s.capture.as_ref()?;
        Some(
            json!({"ocr":c.ocr,"pages":c.pages,"dropped":c.dropped,"unclassified":c.unclassified,
            "rows":s.details.len().min(100),"expected":c.expected.filter(|&n|n<=1000)}),
        )
    });
    let from_log = |end: Option<&str>| {
        ms(end?)
            .and_then(|n| n.checked_sub(start))
            .filter(|n| (0..=86_400_000).contains(n))
            .map(|n| (n / 1000) as u32)
    };
    let (source, seconds) = [
        r.screen_seconds,
        r.combat.as_ref().and_then(|s| s.seconds),
        from_log(r.ended_at.as_deref()),
        from_log(r.estimated_end.as_deref()),
    ]
    .into_iter()
    .enumerate()
    .find_map(|(i, n)| n.filter(|&n| n <= 86400).map(|n| (i + 1, Some(n))))
    .unwrap_or((0, None));
    let app = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|s| s.parse::<u16>().unwrap());
    let quality = json!({"schema":1,"app":app,"duration_source":source,"duration_seconds":seconds,"capture":capture});
    let map = one(
        Some(&r.map),
        &[
            "streets",
            "customs",
            "woods",
            "factory",
            "interchange",
            "shoreline",
            "reserve",
            "lighthouse",
            "ground-zero",
            "labs",
            "labyrinth",
            "terminal",
            "icebreaker",
            "end-of-the-line",
        ],
    )?;
    let mode = match r.mode.as_deref() {
        Some("Regular") => Some("regular"),
        Some("Pve") => Some("pve"),
        Some("PvpSeason") => Some("seasonal"),
        _ => None,
    };
    let mut payload = json!({"id":hex(&hasher.finalize()),"map":map,"mode":mode,
        "started_at":start.div_euclid(60000)*60000,"quality":quality,
        "outcome":one(r.outcome.as_deref(),&["survived","killed","runner","left","missing"]),
        "role":one(r.role.as_deref(),&["pmc","scav"]),"stats":stats});
    if let Some(v) = r.in_party {
        payload["in_party"] = json!(v);
    }
    Some(payload)
}
fn snapshot(db: &mut Connection, key: &[u8], cutoff: i64) -> rusqlite::Result<()> {
    let ids: Vec<String> = {
        let mut s = db.prepare("SELECT id FROM share_changed ORDER BY id LIMIT 250")?;
        s.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let rows = crate::rows_selected(db, false, true)?;
    let tx = db.transaction()?;
    for r in rows {
        if !ms(&r.started_at).is_some_and(|x| x >= cutoff) {
            continue;
        }
        let Some(p) = payload(&r, key) else { continue };
        let canonical = p.to_string();
        let digest = hex(&Sha256::digest(canonical.as_bytes()));
        tx.execute("INSERT INTO share_outbox(id,revision,payload,digest) VALUES(?,1,?,?) ON CONFLICT(id) DO UPDATE SET revision=revision+1,payload=excluded.payload,digest=excluded.digest,poison=0 WHERE digest<>excluded.digest",params![r.id,canonical,digest])?;
    }
    for id in ids {
        tx.execute("DELETE FROM share_changed WHERE id=?", [id])?;
    }
    tx.commit()
}
fn pending(db: &Connection, limit: u32) -> rusqlite::Result<Vec<(String, i64, Value)>> {
    let mut s=db.prepare("SELECT id,revision,payload FROM share_outbox WHERE revision>acked AND poison<>revision AND id NOT IN (SELECT id FROM excluded_raids) ORDER BY id LIMIT ?")?;
    s.query_map([limit], |r| {
        let id = r.get(0)?;
        let rev = r.get::<_, i64>(1)?;
        let p: String = r.get(2)?;
        let mut v = serde_json::from_str::<Value>(&p)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        v["revision"] = json!(rev);
        Ok((id, rev, v))
    })?
    .collect()
}
struct Reply {
    code: u16,
    body: String,
    retry: Option<u64>,
}
static SEND: Mutex<()> = Mutex::new(());
fn request(path: &str, token: &str, body: Option<Value>) -> io::Result<Reply> {
    let _guard = SEND.lock().map_err(|_| io::Error::other("busy"))?;
    if !windows::sync_enabled() {
        return Err(io::Error::other("offline"));
    }
    let exe = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or(io::Error::other("Windows"))?,
    )
    .join("System32/curl.exe");
    let mut c = Command::new(exe);
    c.args([
        "-q",
        "--proto",
        "=https",
        "--connect-timeout",
        "8",
        "--max-time",
        "25",
        "--max-filesize",
        "262144",
        "--silent",
        "--write-out",
        "\n%{http_code}\n%header{retry-after}",
        "--config",
        "-",
    ])
    .creation_flags(0x08000000)
    .env_remove(TOKEN_ENV)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut config =
        format!("url = \"{BASE}/{path}\"\nheader = \"Authorization: Bearer {token}\"\n");
    if let Some(b) = body {
        let escaped = b.to_string().replace('\\', "\\\\").replace('"', "\\\"");
        config.push_str(&format!(
            "header = \"Content-Type: application/json\"\ndata-binary = \"{escaped}\"\n"
        ));
    }
    let mut child = c.spawn()?;
    child
        .stdin
        .take()
        .ok_or(io::Error::other("stdin"))?
        .write_all(config.as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(io::Error::other("transport"));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let mut parts = raw.rsplitn(3, '\n');
    let retry = parts.next().and_then(|x| x.trim().parse::<u64>().ok());
    let code = parts
        .next()
        .and_then(|x| x.trim().parse().ok())
        .ok_or(io::Error::other("status"))?;
    let body = parts.next().unwrap_or("").to_string();
    Ok(Reply { code, body, retry })
}
// Daily upload quotas reset at UTC midnight. Spread simultaneous retries.
fn retry_delay(code: u16, retry: Option<u64>, attempt: u32, jitter: u8) -> u64 {
    let ceiling = if code == 429 { 86401 } else { 3600 };
    let wait = retry.unwrap_or(0).min(ceiling);
    let spread = if wait > 3600 { 120 } else { 5 };
    (5u64 << attempt.min(8)).max(wait) + u64::from(jitter % spread)
}
static BACKOFF: Mutex<(Option<Instant>, u32, bool)> = Mutex::new((None, 0, false));
pub fn tick(shared: &Shared) {
    if !windows::sync_enabled() {
        if let Ok(mut a) = shared.lock() {
            a.sync = "off";
        }
        return;
    }
    let Ok(mut back) = BACKOFF.lock() else { return };
    if back.0.is_some_and(|next| Instant::now() < next) {
        return;
    }
    let Ok(mut a) = shared.lock() else { return };
    if a.demo {
        return;
    }
    let Some(key) = credential(&a.db) else {
        a.sync = "auth";
        return;
    };
    let Ok((cutoff, reg)) = a.db.query_row(
        "SELECT cutoff,registered FROM share_v2 WHERE singleton=1",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
    ) else {
        return;
    };
    if snapshot(&mut a.db, &key, cutoff).is_err() {
        a.sync = "error";
        return;
    }
    let Ok(batch) = pending(&a.db, if back.2 { 1 } else { 25 }) else {
        a.sync = "error";
        return;
    };
    drop(a);
    let bearer = token(&key);
    let response = if !reg {
        request("register", &bearer, Some(json!({"version":VERSION})))
    } else if batch.is_empty() {
        if let Ok(mut a) = shared.lock() {
            let poisoned=a.db.query_row("SELECT EXISTS(SELECT 1 FROM share_outbox WHERE poison=revision AND revision>acked)",[],|r|r.get::<_,bool>(0)).unwrap_or(true);
            a.sync = if poisoned { "error" } else { "ok" };
        }
        return;
    } else {
        request(
            "raids",
            &bearer,
            Some(
                json!({"version":VERSION,"raids":batch.iter().map(|(_,_,v)|v).collect::<Vec<_>>()}),
            ),
        )
    };
    let Ok(mut a) = shared.lock() else { return };
    // A reply from an old installation must never acknowledge a new one
    // created after a reset.
    if !credential(&a.db).is_some_and(|current| current[..48] == key[..48]) {
        return;
    }
    match response {
        Ok(Reply {
            code: 200 | 204, ..
        }) => {
            let ack = if !reg {
                a.db.execute("UPDATE share_v2 SET registered=1", [])
                    .map(|_| ())
            } else {
                (|| -> rusqlite::Result<()> {
                    let tx = a.db.transaction()?;
                    for (id, rev, _) in &batch {
                        tx.execute(
                            "UPDATE share_outbox SET acked=max(acked,?), payload=CASE WHEN revision=? THEN '' ELSE payload END WHERE id=?",
                            params![rev,rev,id],
                        )?;
                    }
                    tx.commit()
                })()
            };
            if ack.is_err() {
                a.sync = "error";
                return;
            }
            back.0 = None;
            back.1 = 0;
            back.2 = false;
            a.sync = "ok";
        }
        Ok(Reply {
            code: 400 | 409 | 413 | 422,
            ..
        }) if reg && !batch.is_empty() => {
            if batch.len() == 1 {
                let (id, rev, _) = &batch[0];
                let _ = a.db.execute(
                    "UPDATE share_outbox SET poison=? WHERE id=? AND revision=?",
                    params![rev, id, rev],
                );
                back.2 = false;
            } else {
                back.2 = true;
            }
            back.0 = Some(Instant::now() + Duration::from_secs(5));
            a.sync = "error";
        }
        response => {
            let (code, retry) = response.map(|r| (r.code, r.retry)).unwrap_or((0, None));
            back.1 = (back.1 + 1).min(8);
            let mut jitter = [0u8; 1];
            let _ = random(&mut jitter);
            let delay = retry_delay(code, retry, back.1, jitter[0]);
            back.0 = Some(Instant::now() + Duration::from_secs(delay));
            a.sync = match code {
                401 | 403 => "auth",
                404 | 405 => "unavailable",
                _ => "error",
            };
        }
    }
}
pub fn stats(shared: &Shared, mode: &str, map: Option<&str>) -> Option<Value> {
    if !windows::sync_enabled() {
        return None;
    }
    let a = shared.lock().ok()?;
    if a.demo
        || !a
            .db
            .query_row(
                "SELECT registered FROM share_v2 WHERE singleton=1",
                [],
                |r| r.get::<_, bool>(0),
            )
            .ok()?
    {
        return None;
    }
    let key = credential(&a.db)?;
    drop(a);
    let map = one(
        map,
        &[
            "streets",
            "customs",
            "woods",
            "factory",
            "interchange",
            "shoreline",
            "reserve",
            "lighthouse",
            "ground-zero",
            "labs",
            "labyrinth",
            "terminal",
            "icebreaker",
            "end-of-the-line",
        ],
    );
    let path = match map {
        Some(m) => format!("stats?mode={mode}&map={m}"),
        None => format!("stats?mode={mode}"),
    };
    let r = request(&path, &token(&key), None).ok()?;
    (r.code == 200)
        .then(|| serde_json::from_str(&r.body).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_services_keep_local_queue_and_credentials_unchanged() {
        assert!(!windows::APP_SERVICES_ENABLED);
        let fresh = Connection::open_in_memory().unwrap();
        initialize(&fresh).unwrap();
        assert_eq!(
            fresh
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name LIKE 'share_%'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(crate::SCHEMA).unwrap();
        schema(&db).unwrap();
        // An older payload would be reduced by the enabled startup migration.
        // Paused startup must not touch it or the installation credential.
        let raw = r#"{"started_at":123456789,"ended_at":123466789,"stats":{"kills":1}}"#;
        db.execute("INSERT INTO share_outbox(id,revision,payload,digest,acked,poison) VALUES ('old',7,?1,'digest',3,2)", [raw]).unwrap();
        db.execute("INSERT INTO share_v2(singleton,cutoff,credential,registered) VALUES(1,123,x'010203',1)", []).unwrap();
        db.execute("INSERT INTO share_changed(id) VALUES('pending')", [])
            .unwrap();
        let trigger_count = |db: &Connection| {
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name LIKE 'share_%'",
                [],
                |row| row.get::<_, u32>(0),
            )
            .unwrap()
        };
        assert_eq!(
            trigger_count(&db),
            (SHARE_TABLES.len() * SHARE_EVENTS.len()) as u32
        );
        // Existing journal data and an unrelated trigger must also survive.
        db.execute_batch("CREATE TABLE unrelated(n INTEGER); CREATE TRIGGER unrelated_insert AFTER INSERT ON raids BEGIN INSERT INTO unrelated VALUES(1); END;").unwrap();
        initialize(&db).unwrap();
        initialize(&db).unwrap();
        assert_eq!(trigger_count(&db), 0);
        // All three events used to enqueue an id. Exercise new local writes,
        // corrections and deletions as an upgraded journal continues recording.
        db.execute("INSERT INTO raids VALUES ('paused-raid','woods','2026-12-29T05:10:00+00:00',NULL,0,0,1)", []).unwrap();
        db.execute("UPDATE raids SET reconnects=1 WHERE id='paused-raid'", [])
            .unwrap();
        db.execute("INSERT INTO raid_combat VALUES ('paused-raid','{}')", [])
            .unwrap();
        db.execute(
            "UPDATE raid_combat SET data='{\"kills\":0}' WHERE id='paused-raid'",
            [],
        )
        .unwrap();
        db.execute("DELETE FROM raid_combat WHERE id='paused-raid'", [])
            .unwrap();
        assert_eq!(
            db.query_row(
                "SELECT reconnects FROM raids WHERE id='paused-raid'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM unrelated", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            1
        );
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::App {
            arena: Vec::new(),
            db,
            demo: false,
            state: "ready",
            sync: "off",
        }));
        assert!(!enable(&shared));
        assert!(!disable(&shared));
        tick(&shared);
        assert!(stats(&shared, "regular", None).is_none());
        assert!(request("register", "not-a-real-credential", None).is_err());
        let a = shared.lock().unwrap();
        let existing: (i64, String, String, i64, i64) =
            a.db.query_row(
                "SELECT revision,payload,digest,acked,poison FROM share_outbox WHERE id='old'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(existing, (7, raw.into(), "digest".into(), 3, 2));
        let identity: (i64, Vec<u8>, i64) =
            a.db.query_row(
                "SELECT cutoff,credential,registered FROM share_v2 WHERE singleton=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(identity, (123, vec![1, 2, 3], 1));
        assert_eq!(
            a.db.query_row("SELECT count(*) FROM share_changed", [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            a.db.query_row("SELECT id FROM share_changed", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "pending"
        );
        assert_eq!(
            a.db.query_row("SELECT count(*) FROM share_outbox", [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            1
        );
        assert_eq!(a.sync, "off");
    }

    #[test]
    fn quota_wait_and_transient_retries() {
        assert_eq!(retry_delay(429, Some(72000), 1, 0), 72000);
        assert_eq!(retry_delay(429, Some(u64::MAX), 1, 119), 86520);
        assert_eq!(retry_delay(429, Some(60), 1, 0), 60);
        assert_eq!(retry_delay(503, Some(2), 1, 0), 10);
        assert_eq!(retry_delay(0, None, 8, 0), 1280);
    }
    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(crate::SCHEMA).unwrap();
        schema(&db).unwrap();
        db
    }
    #[test]
    fn private_fields_and_revisions() {
        let mut d = db();
        d.execute("INSERT INTO raids VALUES ('private-raid','woods','2026-12-29T05:10:00+00:00',NULL,0,0,1)",[]).unwrap();
        d.execute("INSERT INTO raid_combat VALUES ('private-raid',?)",[r#"{"killer":"SECRET_ATTACKER","killer_type":"GUARD","killer_id":"guard/glukhar","victims":["BEAR"],"details":[{"index":1,"name":"SECRET_VICTIM","npc_id":"boss/tagilla","weapon":"SECRET_OCR","elapsed":7,"hit":"head","distance":"12.3"}],"kills":1}"#]).unwrap();
        let key = [33; 80];
        snapshot(&mut d, &key, ms("2026-12-29T05:00:00+00:00").unwrap()).unwrap();
        let p = pending(&d, 25).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].1, 1);
        let body = p[0].2.to_string();
        for text in [
            "SECRET_ATTACKER",
            "killer_type",
            "killer_id",
            "npc_id",
            "SECRET_VICTIM",
            "SECRET_OCR",
            "private-raid",
        ] {
            assert!(!body.contains(text));
        }
        assert_eq!(p[0].2["stats"]["details"][0]["distance_dm"], 123);
        assert!(p[0].2["stats"]["details"][0]["weapon"].is_null());
        for key in [
            "reconnects",
            "fast_reconnects",
            "preparation",
            "ended_at",
            "estimated_end",
        ] {
            assert!(p[0].2.get(key).is_none());
        }
        assert!(p[0].2["stats"]["details"][0].get("elapsed").is_none());
        assert!(p[0].2["stats"]["details"][0]["faction"].is_null());
        d.execute("UPDATE raids SET reconnects=1", []).unwrap();
        snapshot(&mut d, &key, 0).unwrap();
        assert_eq!(pending(&d, 25).unwrap()[0].1, 1);
        d.execute("UPDATE raids SET ended_at='2026-12-29T05:10:54+00:00'", [])
            .unwrap();
        snapshot(&mut d, &key, 0).unwrap();
        let p = pending(&d, 25).unwrap();
        assert_eq!(p[0].1, 2);
        assert_eq!(p[0].2["quality"]["duration_seconds"], 54);
        assert_eq!(p[0].2["quality"]["duration_source"], 3);
        d.execute("UPDATE share_outbox SET acked=1", []).unwrap();
        assert_eq!(pending(&d, 25).unwrap()[0].1, 2);
        snapshot(&mut d, &key, 0).unwrap();
        assert_eq!(pending(&d, 25).unwrap()[0].1, 2);
    }
    #[test]
    fn progression_roundtrip_and_pmc_only_level() {
        let mut d = db();
        d.execute(
            "INSERT INTO raids VALUES ('progress','end-of-the-line','2026-12-29T05:10:00+00:00',NULL,0,0,1)",
            [],
        )
        .unwrap();
        d.execute("INSERT INTO raid_screen VALUES ('progress','pmc',54)", [])
            .unwrap();
        d.execute(
            "INSERT INTO raid_combat VALUES ('progress',?)",
            [r#"{"victims":[],"armor_damage":226,"fatal_hits":3,"accuracy_bp":900,"xp":168,"pmc_level":52,"xp_parts":{"combat":100,"headshots":20,"not_allowed":1}}"#],
        )
        .unwrap();
        d.execute("INSERT INTO raid_party VALUES ('progress',0)", [])
            .unwrap();
        let local = crate::rows(&d, false).unwrap().remove(0).combat.unwrap();
        assert_eq!((local.xp, local.pmc_level), (Some(168), Some(52)));
        let key = [42; 80];
        snapshot(&mut d, &key, 0).unwrap();
        let packet = pending(&d, 25).unwrap().remove(0).2;
        assert_eq!(packet["map"], "end-of-the-line");
        assert_eq!(packet["in_party"], false);
        assert_eq!(packet["stats"]["armor_damage"], 226);
        assert_eq!(packet["stats"]["fatal_hits"], 3);
        assert_eq!(packet["stats"]["accuracy_bp"], 900);
        assert_eq!(packet["stats"]["xp_parts"], json!({"combat":100}));
        assert!(packet["stats"].get("progress").is_none());
        assert_eq!(packet["stats"]["xp"], 168);
        assert_eq!(packet["stats"]["pmc_level"], 52);
        d.execute("UPDATE raid_screen SET role='scav'", []).unwrap();
        snapshot(&mut d, &key, 0).unwrap();
        let stats = &pending(&d, 25).unwrap()[0].2["stats"];
        assert_eq!(stats["xp"], 168);
        assert!(stats.get("pmc_level").is_none());
        d.execute(
            "UPDATE raid_combat SET data=?",
            [r#"{"victims":[],"xp":0}"#],
        )
        .unwrap();
        let legacy = crate::rows(&d, false).unwrap().remove(0).combat.unwrap();
        assert_eq!((legacy.xp, legacy.pmc_level), (Some(0), None));
    }
    #[test]
    fn old_queue_is_reduced_once_without_importing_history() {
        let d = db();
        let data = json!({"started_at":123456789,"ended_at":123466789,"preparation":50,"stats":{"health_centi":250,"xp_parts":{"combat":30,"search":66},"details":[{"index":1,"elapsed":9}]}});
        d.execute("INSERT INTO share_outbox(id,revision,payload,digest,poison) VALUES ('old',1,?,'old',1)",[data.to_string()]).unwrap();
        schema(&d).unwrap();
        schema(&d).unwrap();
        let (_, rev, v) = pending(&d, 25).unwrap().remove(0);
        assert_eq!(rev, 2);
        assert_eq!(v["quality"]["duration_seconds"], 10);
        assert_eq!(v["started_at"], 123420000);
        assert_eq!(
            v["stats"],
            json!({"xp_parts":{"combat":30},"details":[{"index":1}]})
        );
        assert!(v.get("preparation").is_none());
    }
    #[test]
    fn quality_packet_is_numeric_and_minimal() {
        let mut d = db();
        d.execute(
            "INSERT INTO raids VALUES ('fixture','customs','2026-12-29T05:10:23+00:00',NULL,2,1,1)",
            [],
        )
        .unwrap();
        d.execute("INSERT INTO raid_screen VALUES ('fixture','pmc',123)", [])
            .unwrap();
        let data = json!({"victims":["GUARD"],"details":[{"index":3,"weapon":"Мосина Снайперская","faction":"GUARD","name":"PRIVATE","elapsed":32}],
            "capture":{"ocr":1,"pages":[3,2,1,0],"dropped":1,"unclassified":2,"expected":3},
            "bodies":4,"health_centi":350,"xp_parts":{"combat":30,"search":66},"pmc_level":22});
        d.execute(
            "INSERT INTO raid_combat VALUES ('fixture',?)",
            [data.to_string()],
        )
        .unwrap();
        snapshot(&mut d, &[42; 80], 0).unwrap();
        let v = pending(&d, 25).unwrap().remove(0).2;
        assert_eq!(v["started_at"].as_i64().unwrap() % 60000, 0);
        assert_eq!(v["quality"]["duration_source"], 1);
        assert_eq!(v["quality"]["capture"]["rows"], 1);
        assert_eq!(v["quality"]["capture"]["expected"], 3);
        assert_eq!(v["stats"]["details"][0]["faction"], "GUARD");
        assert_eq!(v["stats"]["details"][0]["weapon"], "MOSIN SNIPER");
        for key in [
            "health_centi",
            "bodies",
            "PRIVATE",
            "search",
            "elapsed",
            "preparation",
            "reconnects",
        ] {
            assert!(!v.to_string().contains(key));
        }
        println!("synthetic-packet={v}");
    }
    #[test]
    fn historical_and_excluded_not_sent() {
        let mut d = db();
        d.execute("INSERT INTO raids VALUES ('old','woods','2026-12-28T05:10:00+00:00',NULL,0,0,1),('excluded','woods','2026-12-30T05:10:00+00:00',NULL,0,0,1)",[]).unwrap();
        d.execute("INSERT INTO excluded_raids VALUES ('excluded')", [])
            .unwrap();
        snapshot(&mut d, &[42; 80], ms("2026-12-29T05:00:00+00:00").unwrap()).unwrap();
        assert!(pending(&d, 25).unwrap().is_empty());
    }
}

#[test]
fn cyrillic_m4_is_still_allowlisted() {
    assert_eq!(weapon(Some("М4А1")).as_deref(), Some("M4A1"));
    assert_eq!(weapon(Some("М4А1 user")), None);
    assert_eq!(weapon(Some("М9А3")).as_deref(), Some("M9A3"));
    assert_eq!(
        weapon(Some("Мосина Снайперская")).as_deref(),
        Some("MOSIN SNIPER")
    );
}
