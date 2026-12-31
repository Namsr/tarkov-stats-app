use crate::{RaidRow, Shared, TOKEN_ENV, windows};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Write},
    os::windows::{ffi::OsStringExt, process::CommandExt},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
const BASE: &str = "https://tarkovstats.ru/api/app/v3";
const VERSION: u32 = 3;
const DAY_MS: i64 = 86_400_000;
const CORRECTION_DAYS: i64 = 14;
const MAX_REQUEST: usize = 512 * 1024;
const MAX_RESPONSE: u64 = 262_144;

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
    fn GetSystemDirectoryW(path: *mut u16, size: u32) -> u32;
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
    schema(db)
}

pub(crate) fn schema(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS share_changed(id TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS share_v3(singleton INTEGER PRIMARY KEY CHECK(singleton=1),cutoff INTEGER NOT NULL,credential BLOB NOT NULL,registered INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS share_outbox(id TEXT PRIMARY KEY,revision INTEGER NOT NULL,payload TEXT NOT NULL,digest TEXT NOT NULL,acked INTEGER NOT NULL DEFAULT 0,poison INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS share_choice(singleton INTEGER PRIMARY KEY CHECK(singleton=1),state INTEGER NOT NULL CHECK(state IN (0,1,2)));
        INSERT OR IGNORE INTO share_choice VALUES(1,0);
        CREATE TABLE IF NOT EXISTS share_policy(singleton INTEGER PRIMARY KEY CHECK(singleton=1),version INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS share_skipped(id TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS share_predating(id TEXT PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS share_days(id TEXT PRIMARY KEY,day INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS share_activity(singleton INTEGER PRIMARY KEY CHECK(singleton=1),day INTEGER NOT NULL);
        DROP TABLE IF EXISTS share_admission_stop;
        CREATE TABLE IF NOT EXISTS share_local_window(id TEXT PRIMARY KEY,reason INTEGER NOT NULL CHECK(reason IN (400,410)));
        CREATE TABLE IF NOT EXISTS share_blocked(id TEXT PRIMARY KEY,reason INTEGER NOT NULL CHECK(reason IN (409,410)));")?;
    // The superseded v2 sharing draft never shipped to users. Its old consent, keys,
    // queued payloads and pending withdrawal state must not authorize the aggregate protocol.
    if tx
        .query_row(
            "SELECT version FROM share_policy WHERE singleton=1",
            [],
            |r| r.get::<_, u8>(0),
        )
        .optional()?
        != Some(6)
    {
        tx.execute_batch("DELETE FROM share_outbox; DELETE FROM share_changed; DELETE FROM share_skipped;
            DELETE FROM share_predating; DELETE FROM share_days; DELETE FROM share_local_window; DELETE FROM share_blocked; DELETE FROM share_activity; DELETE FROM share_v3; DROP TABLE IF EXISTS share_v2;
            UPDATE share_choice SET state=0; DROP TABLE IF EXISTS share_contact;
            INSERT INTO share_policy VALUES(1,6) ON CONFLICT(singleton) DO UPDATE SET version=6;")?;
    }
    for table in SHARE_TABLES {
        for (event, reference) in SHARE_EVENTS {
            tx.execute_batch(&format!("DROP TRIGGER IF EXISTS share_{table}_{event};
                CREATE TRIGGER IF NOT EXISTS new_only_{table}_{event} AFTER {event} ON {table}
                WHEN (SELECT state FROM share_choice WHERE singleton=1)=1
                BEGIN INSERT INTO share_changed(id) VALUES ({reference}.id) ON CONFLICT(id) DO NOTHING; END;"))?;
        }
    }
    tx.commit()
}
fn credential(db: &Connection) -> Option<Vec<u8>> {
    let b: Vec<u8> = db
        .query_row(
            "SELECT credential FROM share_v3 WHERE singleton=1",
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

pub(crate) fn valid_privacy_case(case: &str) -> bool {
    case.len() == 64
        && case
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivacyPurpose {
    Review,
    Correction,
    Revoke,
    Erase,
}
impl PrivacyPurpose {
    fn wire(self) -> &'static str {
        match self {
            Self::Review => "review",
            Self::Correction => "correction",
            Self::Revoke => "revoke",
            Self::Erase => "erase",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivacyVerification {
    Verified,
    InvalidCase,
    MissingCredential,
    PauseFailed,
    NotVerified,
    Expired,
    Temporary,
    Unavailable,
    Failed,
}

// Separate explicit user action, never invoked by monitor/tick. This proves
// possession to the private request handler without disclosing the bearer to
// the maintainer, creating a credential, or resuming statistics sharing.
pub(crate) fn verify_privacy_case(
    shared: &Shared,
    case: &str,
    purpose: PrivacyPurpose,
) -> PrivacyVerification {
    verify_privacy_with(shared, case, purpose, disable, |path, key, body| {
        start_request(path, key, Some(body))?()
    })
}

fn verify_privacy_with(
    shared: &Shared,
    case: &str,
    purpose: PrivacyPurpose,
    pause: impl FnOnce(&Shared) -> bool,
    send: impl FnOnce(&str, &str, Value) -> io::Result<Reply>,
) -> PrivacyVerification {
    use PrivacyVerification::*;
    if !valid_privacy_case(case) {
        return InvalidCase;
    }
    // A user explicitly confirming revocation or erasure asks to stop future sharing.
    // Do so before authenticating the case; keep the existing DPAPI key and
    // journal. No successful verification is claimed if local pause fails.
    if matches!(purpose, PrivacyPurpose::Revoke | PrivacyPurpose::Erase) && !pause(shared) {
        return PauseFailed;
    }
    let Some(mut key) = shared
        .lock()
        .ok()
        .and_then(|a| if a.demo { None } else { credential(&a.db) })
    else {
        return MissingCredential;
    };
    let bearer = token(&key);
    key.fill(0);
    // No shared DB/UI lock across network I/O; no retry or state mutation.
    match send(
        "privacy/confirm",
        &bearer,
        json!({"version": VERSION, "case": case, "purpose": purpose.wire()}),
    ) {
        Ok(Reply { code: 204, .. }) => Verified,
        Ok(Reply {
            code: 400 | 422, ..
        }) => InvalidCase,
        Ok(Reply {
            code: 401 | 403, ..
        }) => NotVerified,
        Ok(Reply { code: 410, .. }) => Expired,
        Ok(Reply {
            code: 429 | 503, ..
        }) => Temporary,
        Ok(Reply {
            code: 404 | 405, ..
        }) => Unavailable,
        _ => Failed,
    }
}
fn state(db: &Connection) -> rusqlite::Result<u8> {
    db.query_row(
        "SELECT state FROM share_choice WHERE singleton=1",
        [],
        |r| r.get(0),
    )
}

fn begin_epoch(db: &mut Connection, cutoff: i64, new_blob: Option<&[u8]>) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    // Never replay pre-consent or paused snapshots (including queues from old versions).
    tx.execute_batch(
        "DELETE FROM share_outbox; DELETE FROM share_changed; DELETE FROM share_skipped;
        DELETE FROM share_predating; DELETE FROM share_days; DELETE FROM share_local_window; DELETE FROM share_blocked; INSERT INTO share_predating SELECT id FROM raids;",
    )?;
    if let Some(blob) = new_blob {
        tx.execute(
            "INSERT INTO share_v3(singleton,cutoff,credential) VALUES(1,?,?)",
            params![cutoff, blob],
        )?;
    } else if tx.execute(
        "UPDATE share_v3 SET cutoff=?,registered=0 WHERE singleton=1",
        [cutoff],
    )? != 1
    {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    tx.execute("UPDATE share_choice SET state=1 WHERE singleton=1", [])?;
    tx.commit()
}

pub fn apply_setup_choice(shared: &Shared) {
    // Interactive Setup records the user's selection, not simply the default.
    match windows::share_decision() {
        windows::ShareDecision::SetupNew(at) => {
            let now = Utc::now().timestamp_millis();
            // Fail closed on corrupted data or a clock rollback. The user can
            // still explicitly turn sharing on in Settings against the new clock.
            let Some(cutoff) = ms(&at).filter(|&n| n > 0 && n <= now) else {
                return;
            };
            let _ = enable_at(shared, cutoff);
        }
        windows::ShareDecision::SetupLocal => {
            let _ = disable(shared);
        }
        _ => {}
    }
}
pub fn enable(shared: &Shared) -> bool {
    enable_at(shared, Utc::now().timestamp_millis())
}
fn enable_at(shared: &Shared, cutoff: i64) -> bool {
    let Ok(mut a) = shared.lock() else {
        return false;
    };
    if a.demo {
        return false;
    }
    let exists =
        a.db.query_row("SELECT EXISTS(SELECT 1 FROM share_v3)", [], |r| {
            r.get::<_, bool>(0)
        })
        .unwrap_or(true);
    let blob = if exists {
        if credential(&a.db).is_none() {
            return false;
        }
        None
    } else {
        let mut key = [0; 80];
        if random(&mut key).is_err() {
            return false;
        }
        let encrypted = crypt(&key, true);
        key.fill(0);
        let Ok(blob) = encrypted else { return false };
        Some(blob)
    };
    if begin_epoch(&mut a.db, cutoff, blob.as_deref()).is_err() {
        return false;
    }
    if !windows::save_sync(true) {
        let _ = a.db.execute("UPDATE share_choice SET state=0", []);
        return false;
    }
    a.sync = "waiting";
    true
}
pub fn disable(shared: &Shared) -> bool {
    disable_with(shared, windows::save_sync)
}

fn disable_with(shared: &Shared, save: impl FnOnce(bool) -> bool) -> bool {
    let Ok(mut a) = shared.lock() else {
        return false;
    };
    if a.demo {
        return false;
    }
    if a.db.execute("UPDATE share_choice SET state=0", []).is_err() {
        return false;
    }
    a.sync = "off";
    save(false)
}
pub fn effective_enabled(shared: &Shared) -> bool {
    shared
        .lock()
        .ok()
        .is_some_and(|a| !a.demo && effective(&a.db, windows::sync_enabled()))
}
fn effective(db: &Connection, preference: bool) -> bool {
    preference && state(db).ok() == Some(1)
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
    hasher.update(b"tarkov-app-raid-v3\0");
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
    )
    .unwrap_or("unknown");
    let mode = match r.mode.as_deref() {
        Some("Regular") => Some("regular"),
        Some("Pve") => Some("pve"),
        Some("PvpSeason") => Some("seasonal"),
        _ => None,
    };
    let mut payload = json!({"id":hex(&hasher.finalize()),"map":map,"mode":mode,
        "day":start.div_euclid(DAY_MS),"duration_seconds":seconds,"cycle_id":null,"quality":quality,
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
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM share_predating WHERE id=?)",
            [&r.id],
            |r| r.get::<_, bool>(0),
        )? {
            continue;
        }
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM share_blocked WHERE id=?)",
            [&r.id],
            |r| r.get::<_, bool>(0),
        )? {
            continue;
        }
        let Some(start) = ms(&r.started_at) else {
            tx.execute("INSERT OR IGNORE INTO share_skipped(id) VALUES(?)", [&r.id])?;
            tx.execute("DELETE FROM share_outbox WHERE id=? AND acked=0", [&r.id])?;
            continue;
        };
        if start < cutoff {
            tx.execute("DELETE FROM share_outbox WHERE id=? AND acked=0", [&r.id])?;
            continue;
        }
        let Some(mut p) = payload(&r, key) else {
            tx.execute("INSERT OR IGNORE INTO share_skipped(id) VALUES(?)", [&r.id])?;
            tx.execute("DELETE FROM share_outbox WHERE id=? AND acked=0", [&r.id])?;
            continue;
        };
        // Fix the UTC epoch-day on first snapshot; a replay or late OCR may never move
        // a raid across the server's deduplication/correction day boundary.
        tx.execute(
            "INSERT OR IGNORE INTO share_days(id,day) VALUES(?,?)",
            params![r.id, start.div_euclid(DAY_MS)],
        )?;
        let day: i64 = tx.query_row("SELECT day FROM share_days WHERE id=?", [&r.id], |r| {
            r.get(0)
        })?;
        p["day"] = json!(day);
        tx.execute("DELETE FROM share_skipped WHERE id=?", [&r.id])?;
        let canonical = p.to_string();
        let digest = hex(&Sha256::digest(canonical.as_bytes()));
        tx.execute("INSERT INTO share_outbox(id,revision,payload,digest) VALUES(?,1,?,?) ON CONFLICT(id) DO UPDATE SET revision=revision+1,payload=excluded.payload,digest=excluded.digest,poison=0 WHERE digest<>excluded.digest",params![r.id,canonical,digest])?;
    }
    for id in ids {
        tx.execute("DELETE FROM share_changed WHERE id=?", [id])?;
    }
    tx.commit()
}
fn expire_local(db: &Connection, today: i64) -> rusqlite::Result<()> {
    // Match the server's UTC epoch-day contract: exactly today−14 is accepted.
    // Avoid transmitting out-of-window reports. Keep a separate local-clock
    // decision from a final server rejection: a corrected clock can make it eligible.
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM share_local_window WHERE id IN (SELECT id FROM share_days WHERE day BETWEEN ? AND ?)",
        params![today-CORRECTION_DAYS,today])?;
    tx.execute(
        "INSERT INTO share_local_window(id,reason)
         SELECT o.id,CASE WHEN d.day<? THEN 410 ELSE 400 END FROM share_outbox o JOIN share_days d USING(id)
         WHERE o.revision>o.acked AND (d.day<? OR d.day>?)
         ON CONFLICT(id) DO UPDATE SET reason=excluded.reason",
         params![today-CORRECTION_DAYS,today-CORRECTION_DAYS,today]
    )?;
    tx.commit()
}
fn pending(db: &Connection, limit: u32) -> rusqlite::Result<Vec<(String, i64, Value)>> {
    let mut s=db.prepare("SELECT id,revision,payload FROM share_outbox WHERE revision>acked AND poison<>revision AND id NOT IN (SELECT id FROM excluded_raids) AND id NOT IN (SELECT id FROM share_skipped) AND id NOT IN(SELECT id FROM share_blocked) AND id NOT IN(SELECT id FROM share_local_window) ORDER BY id LIMIT ?")?;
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
    retry: Option<u64>,
}

fn start_request(
    path: &str,
    token: &str,
    body: Option<Value>,
) -> io::Result<impl FnOnce() -> io::Result<Reply> + use<>> {
    start_on(Endpoint::Production, path, token, body)
}
enum Endpoint {
    Production,
    #[cfg(test)]
    Local(std::net::SocketAddrV4),
}
fn request_body(path: &str, bearer: &str, body: Option<Value>) -> io::Result<String> {
    let lowerhex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !matches!(path, "register" | "raids" | "activity" | "privacy/confirm")
        || !bearer.split_once('.').is_some_and(|(id, key)| {
            id.len() == 32 && key.len() == 64 && lowerhex(id) && lowerhex(key)
        })
    {
        return Err(io::Error::other(
            "invalid endpoint or installation credential",
        ));
    }
    let body = body.ok_or(io::Error::other("missing JSON payload"))?;
    if path == "privacy/confirm"
        && !body.as_object().is_some_and(|o| {
            o.len() == 3
                && o.get("version").and_then(Value::as_u64) == Some(u64::from(VERSION))
                && o.get("case")
                    .and_then(Value::as_str)
                    .is_some_and(valid_privacy_case)
                && matches!(
                    o.get("purpose").and_then(Value::as_str),
                    Some("review" | "correction" | "revoke" | "erase")
                )
        })
    {
        return Err(io::Error::other("invalid privacy verification payload"));
    }
    let body = body.to_string();
    if body.len() > MAX_REQUEST {
        return Err(io::Error::other("request exceeds allowed size"));
    }
    Ok(body)
}
fn parse_reply(raw: &[u8]) -> io::Result<Reply> {
    let raw = String::from_utf8_lossy(raw);
    let mut parts = raw.rsplitn(3, '\n');
    let retry = parts.next().and_then(|x| x.trim().parse::<u64>().ok());
    let code = parts
        .next()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|x| x.parse::<u16>().ok())
        .filter(|n| (100..=599).contains(n))
        .ok_or(io::Error::other("invalid HTTP status"))?;
    if parts.next().is_none() {
        return Err(io::Error::other("missing HTTP response separator"));
    }
    Ok(Reply { code, retry })
}
fn endpoint_base(endpoint: &Endpoint) -> io::Result<(String, &'static str)> {
    match endpoint {
        Endpoint::Production => Ok((BASE.to_string(), "=https")),
        #[cfg(test)]
        Endpoint::Local(addr) if addr.ip().is_loopback() => {
            Ok((format!("http://{addr}/api/app/v3"), "=http"))
        }
        #[cfg(test)]
        Endpoint::Local(_) => Err(io::Error::other("test server must be local")),
    }
}
fn system_curl() -> io::Result<std::path::PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(io::Error::other("Windows system directory unavailable"));
    }
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len]));
    if !path.is_absolute() {
        return Err(io::Error::other("invalid system directory"));
    }
    Ok(path.join("curl.exe"))
}
fn start_on(
    endpoint: Endpoint,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> io::Result<impl FnOnce() -> io::Result<Reply> + use<>> {
    let body = request_body(path, token, body)?;
    let (base, proto) = endpoint_base(&endpoint)?;
    let exe = system_curl()?;
    let mut c = Command::new(exe);
    c.args([
        "-q",
        "--proto",
        proto,
        "--proto-redir",
        proto,
        "--max-redirs",
        "0",
        "--tlsv1.2",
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
    .env_remove("SSLKEYLOGFILE")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut config =
        format!("url = \"{base}/{path}\"\nheader = \"Authorization: Bearer {token}\"\n");
    let escaped = body.replace('\\', "\\\\").replace('"', "\\\"");
    config.push_str(&format!(
        "header = \"Content-Type: application/json\"\ndata-binary = \"{escaped}\"\n"
    ));
    #[cfg(test)]
    if matches!(endpoint, Endpoint::Local(_)) {
        c.args(["--noproxy", "*"]);
    }
    let mut child = c.spawn()?;
    let written = child
        .stdin
        .take()
        .ok_or(io::Error::other("stdin"))
        .and_then(|mut pipe| pipe.write_all(config.as_bytes()));
    if let Err(e) = written {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(move || {
        // curl's max-filesize is a first guard; independently bound response memory,
        // including chunked/unknown-length bodies and the appended status trailer.
        let mut raw = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or(io::Error::other("stdout"))
            .and_then(|pipe| pipe.take(MAX_RESPONSE + 129).read_to_end(&mut raw));
        if read.is_err() || raw.len() as u64 > MAX_RESPONSE + 128 {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other(
                "response exceeds allowed size or transport failed",
            ));
        }
        if !child.wait()?.success() {
            return Err(io::Error::other("transport"));
        }
        parse_reply(&raw)
    })
}
// Daily upload quotas reset at UTC midnight. Spread simultaneous retries.
fn retry_delay(code: u16, retry: Option<u64>, attempt: u32, jitter: u8) -> u64 {
    let ceiling = if code == 429 { 86401 } else { 3600 };
    let wait = retry.unwrap_or(0).min(ceiling);
    let spread = if wait > 3600 { 120 } else { 5 };
    (5u64 << attempt.min(8)).max(wait) + u64::from(jitter % spread)
}
#[derive(Default)]
struct Retry {
    next: Option<Instant>,
    attempts: u32,
    single: bool,
    epoch: Option<i64>,
}
static BACKOFF: Mutex<Retry> = Mutex::new(Retry {
    next: None,
    attempts: 0,
    single: false,
    epoch: None,
});
pub fn tick(shared: &Shared) {
    if let Ok(mut back) = BACKOFF.try_lock() {
        tick_launch(shared, &mut back, windows::sync_enabled, start_request);
    }
}
#[cfg(test)]
fn tick_with(
    shared: &Shared,
    back: &mut Retry,
    enabled: impl Fn() -> bool,
    send: impl Fn(&str, &str, Option<Value>) -> io::Result<Reply>,
) {
    tick_launch_at(
        shared,
        back,
        enabled,
        |p, k, v| {
            let r = send(p, k, v);
            Ok(move || r)
        },
        ms("2026-12-31T12:00:00Z").unwrap().div_euclid(DAY_MS),
    );
}
fn tick_launch<T: FnOnce() -> io::Result<Reply>>(
    shared: &Shared,
    back: &mut Retry,
    enabled: impl Fn() -> bool,
    launch: impl Fn(&str, &str, Option<Value>) -> io::Result<T>,
) {
    tick_launch_at(
        shared,
        back,
        enabled,
        launch,
        Utc::now().timestamp_millis().div_euclid(DAY_MS),
    )
}
fn tick_launch_at<T: FnOnce() -> io::Result<Reply>>(
    shared: &Shared,
    back: &mut Retry,
    enabled: impl Fn() -> bool,
    launch: impl Fn(&str, &str, Option<Value>) -> io::Result<T>,
    today: i64,
) {
    let Ok(mut a) = shared.lock() else { return };
    if a.demo {
        return;
    }
    let choice = match state(&a.db) {
        Ok(n) => n,
        Err(_) => {
            a.sync = "error";
            return;
        }
    };
    if choice != 1 || !enabled() {
        a.sync = "off";
        return;
    }
    let Ok((cutoff, reg)) = a.db.query_row(
        "SELECT cutoff,registered FROM share_v3 WHERE singleton=1",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
    ) else {
        a.sync = "auth";
        return;
    };
    if back.epoch != Some(cutoff) {
        *back = Retry {
            epoch: Some(cutoff),
            ..Default::default()
        };
    }
    if back.next.is_some_and(|next| Instant::now() < next) {
        return;
    }
    let Some(key) = credential(&a.db) else {
        a.sync = "auth";
        return;
    };
    if snapshot(&mut a.db, &key, cutoff).is_err() {
        a.sync = "error";
        return;
    }
    if expire_local(&a.db, today).is_err() {
        a.sync = "error";
        return;
    }
    let Ok(batch) = pending(&a.db, if back.single { 1 } else { 25 }) else {
        a.sync = "error";
        return;
    };
    let active_today =
        a.db.query_row(
            "SELECT day=? FROM share_activity WHERE singleton=1",
            [today],
            |r| r.get::<_, bool>(0),
        )
        .optional()
        .unwrap_or(None)
        .unwrap_or(false);
    let (path, body) = if !reg {
        ("register", json!({"version":VERSION}))
    } else if batch.is_empty() {
        // Registration and accepted raid uploads count active installs too.
        // On days without them, send only one small activity message.
        if active_today {
            a.sync = queue_status(&a.db);
            return;
        }
        ("activity", json!({"version":VERSION}))
    } else {
        (
            "raids",
            json!({"version":VERSION,"raids":batch.iter().map(|(_,_,v)|v).collect::<Vec<_>>()}),
        )
    };
    // Acquire the decision and snapshot under the same application mutex. A request
    // already started can finish after pause; no subsequent upload may start.
    if !enabled() {
        a.sync = "off";
        return;
    }
    let started = launch(path, &token(&key), Some(body)); // Serialize request start with pause.
    drop(a); // Slow network waits never hold the application/UI mutex.
    let response = started.and_then(|complete| complete());
    let Ok(mut a) = shared.lock() else { return };
    if state(&a.db).ok() != Some(choice)
        || !enabled()
        || !a
            .db
            .query_row(
                "SELECT cutoff=? FROM share_v3 WHERE singleton=1",
                [cutoff],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
        || !credential(&a.db).is_some_and(|current| current[..48] == key[..48])
    {
        return;
    }
    match response {
        Ok(Reply { code: 204, .. }) => {
            let ack = (|| -> rusqlite::Result<()> {
                let tx = a.db.transaction()?;
                if !reg {
                    tx.execute("UPDATE share_v3 SET registered=1", [])?;
                } else if path == "raids" {
                    for (id, rev, _) in &batch {
                        tx.execute("UPDATE share_outbox SET acked=max(acked,?),payload=CASE WHEN revision=? THEN '' ELSE payload END WHERE id=?",
                            params![rev,rev,id])?;
                    }
                }
                // Compare client-side request-start day; if midnight passed in flight,
                // the next day's harmless idempotent activity can still be counted.
                tx.execute("INSERT INTO share_activity VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET day=excluded.day",[today])?;
                tx.commit()
            })();
            back.next = None;
            back.attempts = 0;
            back.single = false;
            a.sync = if ack.is_err() {
                "error"
            } else {
                queue_status(&a.db)
            };
        }
        Ok(Reply {
            code: code @ (400 | 409 | 410 | 413 | 422),
            ..
        }) if path == "raids" && !batch.is_empty() => {
            if batch.len() == 1 {
                let (id, rev, _) = &batch[0];
                if matches!(code, 409 | 410) {
                    // The entire rejected batch was rolled back. Only an individually
                    // rejected event becomes local-only; other records can still upload.
                    if a.db
                        .execute(
                            "INSERT OR IGNORE INTO share_blocked(id,reason) VALUES(?,?)",
                            params![id, code],
                        )
                        .is_err()
                    {
                        a.sync = "error";
                        return;
                    }
                } else {
                    let _ = a.db.execute(
                        "UPDATE share_outbox SET poison=? WHERE id=? AND revision=?",
                        params![rev, id, rev],
                    );
                }
                back.single = false;
            } else {
                back.single = true;
            }
            back.next = Some(Instant::now() + Duration::from_secs(5));
            a.sync = if code == 410 && batch.len() == 1 {
                queue_status(&a.db)
            } else {
                "error"
            };
        }
        response => {
            let (code, retry) = response.map(|r| (r.code, r.retry)).unwrap_or((0, None));
            if code == 401 && reg {
                // A restored server may no longer know this installation. Only
                // retry the SAME key; a revoked installation stays revoked.
                let _ = a.db.execute("UPDATE share_v3 SET registered=0", []);
            }
            if code == 429 && path == "raids" && batch.len() > 1 {
                // A receipt quota rejects the entire batch atomically. Keep every
                // pending revision; after the full server backoff try one at a
                // time, rather than hammering or discarding queued records.
                back.single = true;
            }
            back.attempts = (back.attempts + 1).min(8);
            let mut jitter = [0u8; 1];
            let _ = random(&mut jitter);
            back.next = Some(
                Instant::now()
                    + Duration::from_secs(retry_delay(code, retry, back.attempts, jitter[0])),
            );
            a.sync = match code {
                401 | 403 => "auth",
                404 | 405 => "unavailable",
                429 | 503 => "limited",
                _ => "error",
            };
        }
    }
}
fn queue_status(db: &Connection) -> &'static str {
    let exists = |sql| {
        db.query_row(sql, [], |r| r.get::<_, bool>(0))
            .unwrap_or(true)
    };
    if exists(
        "SELECT EXISTS(SELECT 1 FROM share_blocked WHERE reason=409 AND id NOT IN (SELECT id FROM excluded_raids))",
    ) {
        "error"
    } else if exists(
        "SELECT EXISTS(SELECT 1 FROM share_outbox WHERE revision>acked AND poison=revision AND id NOT IN(SELECT id FROM excluded_raids))",
    ) {
        "error"
    } else if exists(
        "SELECT EXISTS(SELECT 1 FROM share_blocked WHERE reason=410 AND id NOT IN (SELECT id FROM excluded_raids) UNION ALL SELECT 1 FROM share_local_window WHERE reason=410 AND id NOT IN (SELECT id FROM excluded_raids))",
    ) {
        "expired"
    } else if exists(
        "SELECT EXISTS(SELECT 1 FROM share_skipped WHERE id NOT IN (SELECT id FROM excluded_raids))",
    ) {
        "partial"
    } else if exists(
        "SELECT EXISTS(SELECT 1 FROM share_changed UNION ALL SELECT 1 FROM share_outbox WHERE revision>acked AND id NOT IN (SELECT id FROM excluded_raids))",
    ) {
        "waiting"
    } else {
        "ok"
    }
}
// Community comparisons are not exposed by the upload-only v3 candidate.
pub fn stats(_shared: &Shared, _mode: &str, _map: Option<&str>) -> Option<Value> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app() -> Shared {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(crate::SCHEMA).unwrap();
        initialize(&db).unwrap();
        std::sync::Arc::new(std::sync::Mutex::new(crate::App {
            arena: Vec::new(),
            db,
            demo: false,
            state: "ready",
            sync: "off",
        }))
    }
    fn add(db: &Connection, id: &str, map: &str, start: &str) {
        db.execute(
            "INSERT INTO raids VALUES(?,?,?,NULL,0,0,1)",
            params![id, map, start],
        )
        .unwrap();
    }
    fn reply(code: u16) -> io::Result<Reply> {
        Ok(Reply { code, retry: None })
    }
    #[test]
    fn preselection_and_legacy_queues_are_not_authority() {
        let app = test_app();
        let mut b = Retry::default();
        let blob = crypt(&[31; 80], true).unwrap();
        {
            let a = app.lock().unwrap();
            a.db.execute(
                "INSERT INTO share_v3(singleton,cutoff,credential,registered) VALUES(1,1,?,1)",
                [&blob],
            )
            .unwrap();
            a.db.execute(
                "INSERT INTO share_outbox VALUES('queued',4,'{}','digest',2,0)",
                [],
            )
            .unwrap();
            add(&a.db, "pre-existing", "woods", "2026-12-30T06:00:00Z");
        }
        for flag in [true, false] {
            tick_with(
                &app,
                &mut b,
                || flag,
                |_, _, _| panic!("traffic before consent"),
            );
        }
        let cut = ms("2026-12-30T05:10:23.456Z").unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, cut, None).unwrap();
            a.db.execute("UPDATE raids SET reconnects=2", []).unwrap();
            add(&a.db, "old-backfilled", "woods", "2026-12-30T05:10:23.455Z");
            add(&a.db, "new", "woods", "2026-12-30T05:10:23.457Z");
        }
        tick_with(&app, &mut b, || false, |_, _, _| panic!("declined upload"));
        tick_with(
            &app,
            &mut b,
            || true,
            |path, k, _| {
                assert_eq!(path, "register");
                assert_eq!(k, token(&[31; 80]));
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut b,
            || true,
            |path, _, body| {
                assert_eq!(path, "raids");
                let p = body.unwrap();
                assert_eq!(p["raids"].as_array().unwrap().len(), 1);
                assert!(p["raids"][0]["stats"].is_null());
                reply(204)
            },
        );
        {
            let a = app.lock().unwrap();
            a.db.execute("INSERT INTO raid_combat VALUES('new','{\"victims\":[],\"kills\":0}'),('old-backfilled','{\"victims\":[],\"kills\":5}')",[]).unwrap();
        }
        let sent_zero = std::cell::Cell::new(false);
        tick_with(
            &app,
            &mut b,
            || true,
            |p, _, body| {
                sent_zero.set(true);
                assert_eq!(p, "raids");
                let v = body.unwrap();
                let rows = v["raids"].as_array().unwrap();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0]["revision"], 2);
                assert_eq!(rows[0]["stats"]["kills"], 0);
                reply(204)
            },
        );
        assert!(
            sent_zero.get(),
            "known OCR zero must actually reach the transport"
        );
        tick_with(&app, &mut b, || true, |_, _, _| panic!("duplicate"));
    }
    #[test]
    fn retries_and_pause_survive_a_new_monitor_session() {
        let app = test_app();
        let mut b = Retry::default();
        let blob = crypt(&[21; 80], true).unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "new", "woods", "2026-12-30T06:00:00Z");
        }
        tick_with(
            &app,
            &mut b,
            || true,
            |p, _, body| {
                assert_eq!(p, "register");
                assert_eq!(body.unwrap(), json!({"version":3}));
                reply(204)
            },
        );
        assert!(
            app.lock()
                .unwrap()
                .db
                .query_row("SELECT registered FROM share_v3", [], |r| r
                    .get::<_, bool>(0))
                .unwrap()
        );
        let sent = std::cell::RefCell::new(None);
        tick_with(
            &app,
            &mut b,
            || true,
            |p, _, body| {
                assert_eq!(p, "raids");
                *sent.borrow_mut() = body;
                reply(503)
            },
        );
        assert!(
            sent.borrow().is_some(),
            "retry fixture must have attempted upload"
        );
        tick_with(&app, &mut b, || true, |_, _, _| panic!("backoff ignored"));
        b.next = None;
        tick_with(
            &app,
            &mut b,
            || true,
            |_, _, body| {
                assert_eq!(sent.borrow().as_ref(), body.as_ref());
                reply(204)
            },
        );
        {
            let a = app.lock().unwrap();
            assert_eq!(
                a.db.query_row("SELECT acked FROM share_outbox WHERE id='new'", [], |r| r
                    .get::<_, u32>(
                    0
                ))
                .unwrap(),
                1
            );
            a.db.execute("UPDATE share_choice SET state=0", []).unwrap();
        }
        tick_with(&app, &mut b, || false, |_, _, _| panic!("upload on pause"));
        schema(&app.lock().unwrap().db).unwrap();
        tick_with(
            &app,
            &mut Retry::default(),
            || true,
            |_, _, _| panic!("paused state lost after restart"),
        );
        assert_eq!(
            app.lock()
                .unwrap()
                .db
                .query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            1
        );
    }
    #[test]
    fn loopback_http_real_curl_register_retry_then_pause() {
        use std::{
            io::{BufRead, BufReader, Read},
            net::{SocketAddr, TcpListener},
            thread,
        };
        let app = test_app();
        let mut back = Retry::default();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(addr) = server.local_addr().unwrap() else {
            panic!()
        };
        let launch = |p: &str, k: &str, v: Option<Value>| start_on(Endpoint::Local(addr), p, k, v);
        // Testing starts before any consent: a nonblocking accept sees no traffic.
        tick_launch(&app, &mut back, || true, launch);
        server.set_nonblocking(true).unwrap();
        assert_eq!(
            server.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        server.set_nonblocking(false).unwrap();
        let recording = thread::spawn(move || {
            let mut messages = vec![];
            for code in [204, 503, 200, 204] {
                let (mut stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = None;
                let mut authorization = None;
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((n, v)) = line.split_once(':') {
                        if n.eq_ignore_ascii_case("content-length") {
                            length = Some(v.trim().parse::<usize>().unwrap());
                        }
                        if n.eq_ignore_ascii_case("authorization") {
                            authorization = Some(v.trim().to_owned());
                        }
                    }
                }
                let n = length.unwrap();
                assert!(n < 510_000);
                let mut data = vec![0; n];
                reader.read_exact(&mut data).unwrap();
                messages.push((
                    first
                        .split_whitespace()
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(" "),
                    authorization.unwrap(),
                    serde_json::from_slice::<Value>(&data).unwrap(),
                ));
                let body = if code == 200 {
                    "<html>not an acknowledgement</html>"
                } else {
                    ""
                };
                write!(
                    stream,
                    "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            messages
        });
        {
            let mut a = app.lock().unwrap();
            add(&a.db, "old", "woods", "2025-01-01T00:00:00Z");
            let blob = crypt(&[23; 80], true).unwrap();
            begin_epoch(
                &mut a.db,
                Utc::now().timestamp_millis() - DAY_MS,
                Some(&blob),
            )
            .unwrap();
            add(&a.db, "new", "woods", &Utc::now().to_rfc3339());
        }
        for _ in 0..4 {
            back.next = None;
            tick_launch(&app, &mut back, || true, launch);
        }
        {
            let a = app.lock().unwrap();
            assert_eq!(a.sync, "ok");
            a.db.execute("UPDATE share_choice SET state=0", []).unwrap();
        }
        tick_launch(&app, &mut back, || false, launch);
        let rec = recording.join().unwrap();
        assert_eq!(
            rec.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
            [
                "POST /api/app/v3/register",
                "POST /api/app/v3/raids",
                "POST /api/app/v3/raids",
                "POST /api/app/v3/raids"
            ]
        );
        assert!(
            rec.iter()
                .all(|m| m.1 == format!("Bearer {}", token(&[23; 80])))
        );
        assert_eq!(rec[0].2, json!({"version":3}));
        assert_eq!(rec[1].2, rec[2].2);
        assert_eq!(rec[1].2, rec[3].2);
        assert_eq!(rec[1].2["raids"].as_array().unwrap().len(), 1);
        assert_eq!(app.lock().unwrap().sync, "off");
    }
    #[test]
    fn only_204_acknowledges_committed_operations() {
        let app = test_app();
        let mut b = Retry::default();
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&[29; 80], true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "new", "woods", "2026-12-30T06:00:00Z");
        }
        for path in ["register", "raids"] {
            for code in [200, 301, 302, 307, 308, 204] {
                b.next = None;
                let called = std::cell::Cell::new(false);
                tick_with(
                    &app,
                    &mut b,
                    || true,
                    |actual, _, _| {
                        called.set(true);
                        assert_eq!(actual, path);
                        Ok(Reply { code, retry: None })
                    },
                );
                assert!(called.get(), "expected HTTP attempt {path} {code}");
                let a = app.lock().unwrap();
                let reg: bool =
                    a.db.query_row("SELECT registered FROM share_v3", [], |r| r.get(0))
                        .unwrap();
                assert_eq!(reg, path == "raids" || code == 204);
                let acked: u32 =
                    a.db.query_row("SELECT acked FROM share_outbox WHERE id='new'", [], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(acked, u32::from(path == "raids" && code == 204));
            }
        }
        assert_eq!(app.lock().unwrap().sync, "ok");
    }
    #[test]
    fn restored_server_reregisters_same_key_and_never_bypasses_revocation() {
        let app = test_app();
        let mut b = Retry::default();
        let blob = crypt(&[17; 80], true).unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "new", "woods", "2026-12-30T02:05:00Z");
        }
        for (path, code) in [
            ("register", 204),
            ("raids", 401),
            ("register", 401),
            ("register", 204),
            ("raids", 204),
        ] {
            b.next = None;
            let called = std::cell::Cell::new(false);
            tick_with(
                &app,
                &mut b,
                || true,
                |p, k, _| {
                    called.set(true);
                    assert_eq!(p, path);
                    assert_eq!(k, token(&[17; 80]));
                    reply(code)
                },
            );
            assert!(called.get(), "expected same-key re-registration step");
        }
        assert_eq!(app.lock().unwrap().sync, "ok");
    }
    #[test]
    fn unknown_map_and_late_correction() {
        let app = test_app();
        let mut b = Retry::default();
        let blob = crypt(&[15; 80], true).unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "x", "NOT_TO_LEAVE_PC", "2026-12-30T06:00:00Z");
        }
        tick_with(
            &app,
            &mut b,
            || true,
            |p, _, v| {
                assert_eq!(p, "register");
                assert!(!v.unwrap().to_string().contains("NOT_TO_LEAVE_PC"));
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut b,
            || true,
            |path, _, body| {
                assert_eq!(path, "raids");
                let p = body.unwrap();
                assert_eq!(p["raids"][0]["map"], "unknown");
                assert!(!p.to_string().contains("NOT_TO_LEAVE_PC"));
                reply(204)
            },
        );
        {
            let a = app.lock().unwrap();
            assert_eq!(a.sync, "ok");
            a.db.execute("UPDATE raids SET map='woods' WHERE id='x'", [])
                .unwrap();
        }
        tick_with(
            &app,
            &mut b,
            || true,
            |_, _, v| {
                assert_eq!(v.unwrap()["raids"][0]["map"], "woods");
                reply(204)
            },
        );
        let a = app.lock().unwrap();
        assert_eq!(a.sync, "ok");
        assert_eq!(
            a.db.query_row("SELECT acked FROM share_outbox WHERE id='x'", [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            2
        );
    }

    #[test]
    fn old_draft_is_reset_once_without_touching_journal_or_allowing_network() {
        let app = test_app();
        {
            let a = app.lock().unwrap();
            let b = crypt(&[61; 80], true).unwrap();
            a.db.execute_batch("DELETE FROM share_policy; UPDATE share_choice SET state=2;
                CREATE TABLE share_v2(singleton INTEGER PRIMARY KEY,cutoff INTEGER,credential BLOB,registered INTEGER);
                CREATE TABLE share_contact(singleton INTEGER PRIMARY KEY,phase INTEGER);
                INSERT INTO share_contact VALUES(1,2);
                INSERT INTO share_outbox VALUES('queued',4,'{}','digest',2,0);
                INSERT INTO share_days VALUES('queued',10);
                INSERT INTO share_activity VALUES(1,100);").unwrap();
            a.db.execute("INSERT INTO share_v2 VALUES(1,1,?,1)", [&b])
                .unwrap();
            add(&a.db, "private-local", "woods", "2026-12-30T06:00:00Z");
            initialize(&a.db).unwrap();
            assert_eq!(state(&a.db).unwrap(), 0);
            assert!(credential(&a.db).is_none());
            assert!(pending(&a.db, 25).unwrap().is_empty());
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                1
            );
            assert!(!a.db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='share_v2' OR name='share_contact')",[],|r|r.get::<_,bool>(0)).unwrap());
        }
        tick_with(
            &app,
            &mut Retry::default(),
            || true,
            |_, _, _| panic!("legacy consent or pending deletion authorized transmission"),
        );
        let mut a = app.lock().unwrap();
        let blob = crypt(&[62; 80], true).unwrap();
        begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
        initialize(&a.db).unwrap();
        assert_eq!(state(&a.db).unwrap(), 1);
        assert_eq!(credential(&a.db).unwrap(), vec![62; 80]);
    }

    #[test]
    fn activity_only_after_consent_and_ack_once_per_day() {
        let app = test_app();
        let mut back = Retry::default();
        tick_with(
            &app,
            &mut back,
            || true,
            |_, _, _| panic!("activity before consent"),
        );
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&[63; 80], true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
        }
        tick_with(
            &app,
            &mut back,
            || true,
            |path, _, body| {
                assert_eq!(path, "register");
                assert_eq!(body.unwrap(), json!({"version":3}));
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut back,
            || true,
            |_, _, _| panic!("redundant heartbeat after successful registration"),
        );
        app.lock()
            .unwrap()
            .db
            .execute("UPDATE share_activity SET day=day-1", [])
            .unwrap();
        for code in [200, 503, 204] {
            back.next = None;
            let called = std::cell::Cell::new(false);
            tick_with(
                &app,
                &mut back,
                || true,
                |path, _, body| {
                    called.set(true);
                    assert_eq!(path, "activity");
                    assert_eq!(body.unwrap(), json!({"version":3}));
                    reply(code)
                },
            );
            assert!(called.get(), "daily activity attempt expected");
            let day: i64 = app
                .lock()
                .unwrap()
                .db
                .query_row("SELECT day FROM share_activity", [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                day,
                ms("2026-12-31T12:00:00Z").unwrap().div_euclid(DAY_MS) - i64::from(code != 204)
            );
        }
        schema(&app.lock().unwrap().db).unwrap();
        tick_with(
            &app,
            &mut back,
            || true,
            |_, _, _| panic!("redundant activity on restart"),
        );
        app.lock()
            .unwrap()
            .db
            .execute("UPDATE share_activity SET day=day-1", [])
            .unwrap();
        tick_with(
            &app,
            &mut back,
            || false,
            |_, _, _| panic!("activity after pause"),
        );
    }

    #[test]
    fn rejected_batch_marks_only_single_expired_or_conflicting_event_and_never_acks_it() {
        for status in [409, 410] {
            let app = test_app();
            let mut back = Retry::default();
            {
                let mut a = app.lock().unwrap();
                let blob = crypt(&[64; 80], true).unwrap();
                begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
                add(&a.db, "a-expired", "woods", "2026-12-30T23:59:58Z");
                add(&a.db, "b-fresh", "customs", "2026-12-31T00:01:00Z");
            }
            tick_with(
                &app,
                &mut back,
                || true,
                |path, _, _| {
                    assert_eq!(path, "register");
                    reply(204)
                },
            );
            let old_day = ms("2026-12-30T00:00:00Z").unwrap().div_euclid(86_400_000);
            tick_with(
                &app,
                &mut back,
                || true,
                |path, _, body| {
                    assert_eq!(path, "raids");
                    let p = body.unwrap();
                    assert_eq!(p["raids"].as_array().unwrap().len(), 2);
                    assert_eq!(p["raids"][0]["day"], old_day);
                    reply(status)
                },
            );
            {
                let a = app.lock().unwrap();
                assert_eq!(
                    a.db.query_row("SELECT sum(acked) FROM share_outbox", [], |r| r
                        .get::<_, i64>(0))
                        .unwrap(),
                    0
                );
                a.db.execute(
                    "UPDATE raids SET started_at='2026-12-31T00:00:01Z' WHERE id='a-expired'",
                    [],
                )
                .unwrap();
            }
            back.next = None;
            tick_with(
                &app,
                &mut back,
                || true,
                |path, _, body| {
                    assert_eq!(path, "raids");
                    let p = body.unwrap();
                    assert_eq!(p["raids"].as_array().unwrap().len(), 1);
                    assert_eq!(p["raids"][0]["day"], old_day);
                    reply(status)
                },
            );
            back.next = None;
            tick_with(
                &app,
                &mut back,
                || true,
                |path, _, body| {
                    assert_eq!(path, "raids");
                    let p = body.unwrap();
                    assert_eq!(p["raids"].as_array().unwrap().len(), 1);
                    assert_eq!(p["raids"][0]["map"], "customs");
                    reply(204)
                },
            );
            {
                let a = app.lock().unwrap();
                assert_eq!(
                    a.db.query_row(
                        "SELECT acked FROM share_outbox WHERE id='a-expired'",
                        [],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                    0
                );
                assert_eq!(
                    a.db.query_row(
                        "SELECT acked FROM share_outbox WHERE id='b-fresh'",
                        [],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                    1
                );
                assert_eq!(
                    a.db.query_row(
                        "SELECT reason FROM share_blocked WHERE id='a-expired'",
                        [],
                        |r| r.get::<_, u16>(0)
                    )
                    .unwrap(),
                    status
                );
                a.db.execute(
                    "INSERT INTO raid_combat VALUES('a-expired','{\"victims\":[],\"kills\":3}')",
                    [],
                )
                .unwrap();
                initialize(&a.db).unwrap();
            }
            tick_with(
                &app,
                &mut Retry::default(),
                || true,
                |_, _, _| panic!("terminal contribution replayed"),
            );
            assert_eq!(
                app.lock().unwrap().sync,
                if status == 409 { "error" } else { "expired" }
            );
        }
    }

    #[test]
    fn local_window_rejects_stale_or_future_before_wire_and_keeps_boundary() {
        let app = test_app();
        let mut back = Retry::default();
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&[65; 80], true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "a-stale", "woods", "2026-12-16T12:00:00Z");
            add(&a.db, "b-boundary", "customs", "2026-12-17T12:00:00Z");
            add(&a.db, "c-future", "labs", "2027-01-01T12:00:00Z");
        }
        tick_with(
            &app,
            &mut back,
            || true,
            |path, _, _| {
                assert_eq!(path, "register");
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut back,
            || true,
            |path, _, v| {
                assert_eq!(path, "raids");
                let body = v.unwrap();
                let rows = body["raids"].as_array().unwrap();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0]["map"], "customs");
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut back,
            || true,
            |_, _, _| panic!("out-of-window raid left the PC"),
        );
        {
            let a = app.lock().unwrap();
            assert_eq!(a.sync, "expired");
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                3
            );
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM share_local_window", [], |r| r
                    .get::<_, u32>(0))
                    .unwrap(),
                2
            );
            assert_eq!(
                a.db.query_row("SELECT sum(acked) FROM share_outbox", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            // Corrected local clock: old day becomes eligible again. No server rejection
            // was claimed locally, unlike actual HTTP 410.
            expire_local(
                &a.db,
                ms("2026-12-30T12:00:00Z").unwrap().div_euclid(DAY_MS),
            )
            .unwrap();
            let batch = pending(&a.db, 25).unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].0, "a-stale");
        }
    }

    #[test]
    fn offline_pending_raid_ages_out_at_fourteen_utc_days_before_retry() {
        let app = test_app();
        let mut back = Retry::default();
        let day14 = ms("2026-12-31T12:00:00Z").unwrap().div_euclid(DAY_MS);
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&crypt(&[37; 80], true).unwrap())).unwrap();
            add(&a.db, "offline", "woods", "2026-12-17T12:00:00Z");
        }
        tick_launch_at(
            &app,
            &mut back,
            || true,
            |path, _, _| {
                assert_eq!(path, "register");
                Ok(|| reply(204))
            },
            day14,
        );
        tick_launch_at(
            &app,
            &mut back,
            || true,
            |path, _, body| {
                assert_eq!(path, "raids");
                assert_eq!(body.unwrap()["raids"].as_array().unwrap().len(), 1);
                Ok(|| reply(503))
            },
            day14,
        );
        {
            let a = app.lock().unwrap();
            // The late OCR edit must not move this immutable UTC day forward.
            a.db.execute(
                "INSERT INTO raid_combat VALUES('offline','{\"victims\":[],\"kills\":0}')",
                [],
            )
            .unwrap();
        }
        back.next = None; // machine comes back online after the UTC cutoff
        tick_launch_at(
            &app,
            &mut back,
            || true,
            |path, _, body| {
                assert_eq!(path, "activity", "expired raid must not leave the PC");
                assert_eq!(body.unwrap(), json!({"version":3}));
                Ok(|| reply(204))
            },
            day14 + 1,
        );
        tick_launch_at(
            &app,
            &mut back,
            || true,
            |_, _, _| -> io::Result<fn() -> io::Result<Reply>> {
                panic!("expired raid or redundant heartbeat sent")
            },
            day14 + 1,
        );
        let a = app.lock().unwrap();
        assert_eq!(a.sync, "expired");
        assert_eq!(
            a.db.query_row("SELECT count(*) FROM raids WHERE id='offline'", [], |r| r
                .get::<_, u32>(
                0
            ))
            .unwrap(),
            1
        );
        assert_eq!(
            a.db.query_row(
                "SELECT reason FROM share_local_window WHERE id='offline'",
                [],
                |r| r.get::<_, u16>(0)
            )
            .unwrap(),
            410
        );
        assert_eq!(
            a.db.query_row(
                "SELECT acked FROM share_outbox WHERE id='offline'",
                [],
                |r| r.get::<_, u32>(0)
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn private_installation_credentials_are_protected_and_wire_paths_are_fixed() {
        let mut a = [0u8; 80];
        let mut b = [0u8; 80];
        random(&mut a).unwrap();
        random(&mut b).unwrap();
        assert_ne!(a, b);
        let mut encrypted = crypt(&a, true).unwrap();
        assert_ne!(encrypted.as_slice(), &a);
        assert_eq!(crypt(&encrypted, false).unwrap(), a);
        let middle = encrypted.len() / 2;
        encrypted[middle] ^= 0x80;
        assert!(crypt(&encrypted, false).is_err());
        let bearer = token(&a);
        assert_eq!(bearer.len(), 97);
        let path = system_curl().unwrap();
        assert!(path.is_absolute());
        assert_eq!(path.file_name().unwrap(), "curl.exe");
        assert_eq!(
            endpoint_base(&Endpoint::Production).unwrap(),
            ("https://tarkovstats.ru/api/app/v3".into(), "=https")
        );
        assert!(endpoint_base(&Endpoint::Local("192.0.2.1:1234".parse().unwrap())).is_err());
        for path in [
            "delete",
            "stats",
            "https://example.test",
            "raids\nheader = injected",
        ] {
            assert!(request_body(path, &bearer, Some(json!({"version":3}))).is_err());
        }
        for key in ["bogus", "abc.def", "abc\nAuthorization: injected"] {
            assert!(request_body("register", key, Some(json!({"version":3}))).is_err());
        }
        assert!(
            request_body("raids", &bearer, Some(json!({"x":"A".repeat(MAX_REQUEST)}))).is_err()
        );
        assert!(request_body("register", &bearer, None).is_err());
        assert_eq!(
            request_body("register", &bearer, Some(json!({"version":3}))).unwrap(),
            "{\"version\":3}"
        );
        for malformed in [
            b"204\n".as_slice(),
            b"text\n000\n",
            b"text\nx04\n",
            b"text\n204extra\n",
            b"text\n601\n",
        ] {
            assert!(parse_reply(malformed).is_err());
        }
        assert_eq!(parse_reply(b"fake body\n204\n\n200\n").unwrap().code, 200);
        assert_eq!(parse_reply(b"\n429\n120").unwrap().retry, Some(120));
    }

    #[test]
    fn curl_does_not_follow_redirect_or_accept_oversized_response() {
        use std::{
            io::{BufRead, BufReader, Read},
            net::{SocketAddr, TcpListener},
            thread,
        };
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(addr) = server.local_addr().unwrap() else {
            panic!()
        };
        let destination = target.local_addr().unwrap();
        let key = token(&[66; 80]);
        let worker = thread::spawn(move || {
            // Consume only the test request. Return a 302 to a second isolated
            // localhost listener, then a response larger than the maximum.
            for code in [302, 200, 201] {
                let (mut stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((n, v)) = line.split_once(':') {
                        if n.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse().unwrap()
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                if code == 302 {
                    write!(stream,"HTTP/1.1 302 Found\r\nLocation: http://{destination}/should-not-contact\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else if code == 200 {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        MAX_RESPONSE + 8192
                    )
                    .unwrap();
                    let _ = stream.write_all(&vec![b'X'; (MAX_RESPONSE + 8192) as usize]);
                } else {
                    // Unknown-length response: a bounded reader is still needed
                    // independently of Content-Length.
                    write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").unwrap();
                    let _ = stream.write_all(&vec![b'X'; (MAX_RESPONSE + 8192) as usize]);
                }
            }
        });
        let result = start_on(
            Endpoint::Local(addr),
            "register",
            &key,
            Some(json!({"version":3})),
        )
        .unwrap()()
        .unwrap();
        assert_eq!(result.code, 302);
        target.set_nonblocking(true).unwrap();
        assert_eq!(
            target.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(
            start_on(
                Endpoint::Local(addr),
                "register",
                &key,
                Some(json!({"version":3}))
            )
            .unwrap()()
            .is_err()
        );
        assert!(
            start_on(
                Endpoint::Local(addr),
                "register",
                &key,
                Some(json!({"version":3}))
            )
            .unwrap()()
            .is_err()
        );
        worker.join().unwrap();
    }

    #[test]
    fn explicit_privacy_verification_is_separate_from_consent_and_no_retry_or_new_key() {
        use PrivacyVerification::*;
        let app = test_app();
        let case = "a".repeat(64);
        let purpose = PrivacyPurpose::Correction;
        assert_eq!(
            verify_privacy_with(
                &app,
                &case,
                purpose,
                |_| panic!("correction must not pause"),
                |_, _, _| panic!("missing key leaked request")
            ),
            MissingCredential
        );
        let key = [17; 80];
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&key, true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            a.db.execute("UPDATE share_choice SET state=0", []).unwrap();
            add(&a.db, "local", "woods", "2026-12-30T06:00:00Z");
        }
        let expected = token(&key);
        let cases = [
            (204, Verified),
            (200, Failed),
            (302, Failed),
            (401, NotVerified),
            (410, Expired),
            (429, Temporary),
            (503, Temporary),
            (404, Unavailable),
        ];
        for (code, result) in cases {
            let calls = std::cell::Cell::new(0);
            let got = verify_privacy_with(
                &app,
                &case,
                purpose,
                |_| panic!("correction must not pause"),
                |path, bearer, body| {
                    calls.set(calls.get() + 1);
                    assert_eq!(path, "privacy/confirm");
                    assert_eq!(bearer, expected);
                    assert_eq!(
                        body,
                        json!({"version":3,"case":case,"purpose":"correction"})
                    );
                    reply(code)
                },
            );
            assert_eq!(got, result);
            assert_eq!(calls.get(), 1);
            let a = app.lock().unwrap();
            assert_eq!(state(&a.db).unwrap(), 0);
            assert_eq!(credential(&a.db).unwrap(), key);
            assert_eq!(
                a.db.query_row("SELECT registered FROM share_v3", [], |r| r.get::<_, u8>(0))
                    .unwrap(),
                0
            );
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM share_outbox", [], |r| r
                    .get::<_, u32>(0))
                    .unwrap(),
                0
            );
        }
        assert_eq!(
            verify_privacy_with(
                &app,
                &"A".repeat(64),
                purpose,
                |_| panic!("invalid code must not pause"),
                |_, _, _| panic!("invalid code sent")
            ),
            InvalidCase
        );
        assert_eq!(
            verify_privacy_with(
                &app,
                "bad",
                purpose,
                |_| panic!("invalid code must not pause"),
                |_, _, _| panic!("invalid code sent")
            ),
            InvalidCase
        );
        assert!(
            request_body(
                "privacy/confirm",
                &expected,
                Some(json!({"version":3,"case":case,"purpose":"correction"}))
            )
            .is_ok()
        );
        assert!(
            request_body(
                "privacy/confirm",
                &expected,
                Some(json!({"version":3,"case":case,"purpose":"review","raids":[]}))
            )
            .is_err()
        );
        assert!(
            request_body(
                "privacy/confirm",
                &expected,
                Some(json!({"version":3,"case":case,"purpose":"delete-all"}))
            )
            .is_err()
        );
        assert!(
            request_body(
                "privacy/confirm",
                &expected,
                Some(json!({"version":3,"case":"bad"}))
            )
            .is_err()
        );
        assert!(
            request_body(
                "privacy/confirm?secret=x",
                &expected,
                Some(json!({"version":3,"case":case,"purpose":"correction"}))
            )
            .is_err()
        );
        let mut b = Retry::default();
        tick_with(
            &app,
            &mut b,
            || false,
            |_, _, _| panic!("verification enabled background sharing"),
        );
    }

    #[test]
    fn explicit_revoke_or_erase_pauses_before_verification_or_sends_nothing() {
        for (purpose, scope) in [
            (PrivacyPurpose::Revoke, "revoke"),
            (PrivacyPurpose::Erase, "erase"),
        ] {
            assert_pause_before_privacy_proof(purpose, scope);
        }
    }

    fn assert_pause_before_privacy_proof(purpose: PrivacyPurpose, scope: &str) {
        let app = test_app();
        let key = [73; 80];
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&key, true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "local", "woods", "2026-12-30T06:00:00Z");
        }
        let case = "f".repeat(64);
        assert_eq!(
            verify_privacy_with(
                &app,
                &case,
                purpose,
                |s| disable_with(s, |enabled| {
                    assert!(!enabled);
                    false
                }),
                |_, _, _| panic!("pause failed but sent verification")
            ),
            PrivacyVerification::PauseFailed
        );
        // A transient registry failure must still persist DB-off. The app
        // does not claim verification; a recovered stale on preference
        // cannot restart uploads.
        {
            let a = app.lock().unwrap();
            assert_eq!(state(&a.db).unwrap(), 0);
            assert!(!effective(&a.db, true));
            a.db.execute("UPDATE share_choice SET state=1", []).unwrap();
            assert!(!effective(&a.db, false));
        }
        assert_eq!(
            verify_privacy_with(
                &app,
                &case,
                purpose,
                |shared| disable_with(shared, |enabled| {
                    assert!(!enabled);
                    true
                }),
                |path, bearer, body| {
                    let a = app.lock().unwrap();
                    assert_eq!(state(&a.db).unwrap(), 0);
                    assert_eq!(path, "privacy/confirm");
                    assert_eq!(bearer, token(&key));
                    assert_eq!(body, json!({"version":3,"case":case,"purpose":scope}));
                    reply(204)
                }
            ),
            PrivacyVerification::Verified
        );
        let a = app.lock().unwrap();
        assert_eq!(state(&a.db).unwrap(), 0);
        assert_eq!(credential(&a.db).unwrap(), key);
        assert_eq!(
            a.db.query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn erase_proof_is_scoped_and_never_implicitly_erases_or_restarts() {
        use PrivacyVerification::*;
        let app = test_app();
        let key = [93; 80];
        let case = "e".repeat(64);
        let purpose = PrivacyPurpose::Erase;
        assert_eq!(
            verify_privacy_with(
                &app,
                &case,
                purpose,
                |s| disable_with(s, |_| true),
                |_, _, _| panic!("missing key sent request")
            ),
            MissingCredential
        );
        {
            let mut a = app.lock().unwrap();
            let blob = crypt(&key, true).unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "local", "woods", "2026-12-30T06:00:00Z");
        }
        assert_eq!(
            verify_privacy_with(
                &app,
                "bad",
                purpose,
                |_| panic!("invalid case paused"),
                |_, _, _| panic!("invalid case sent")
            ),
            InvalidCase
        );
        for (code, expected) in [
            (200, Failed),
            (410, Expired),
            (429, Temporary),
            (503, Temporary),
            (204, Verified),
        ] {
            let calls = std::cell::Cell::new(0);
            let result = verify_privacy_with(
                &app,
                &case,
                purpose,
                |s| {
                    disable_with(s, |enabled| {
                        assert!(!enabled);
                        true
                    })
                },
                |path, bearer, body| {
                    calls.set(calls.get() + 1);
                    assert_eq!(state(&app.lock().unwrap().db).unwrap(), 0);
                    assert_eq!(path, "privacy/confirm");
                    assert_eq!(bearer, token(&key));
                    assert_eq!(body, json!({"version":3,"case":case,"purpose":"erase"}));
                    assert!(request_body(path, bearer, Some(body)).is_ok());
                    reply(code)
                },
            );
            assert_eq!(result, expected);
            assert_eq!(calls.get(), 1);
        }
        assert!(!effective_enabled(&app));
        {
            let a = app.lock().unwrap();
            assert_eq!(credential(&a.db).unwrap(), key);
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                1
            );
        }
        let mut back = Retry::default();
        tick_with(
            &app,
            &mut back,
            || true,
            |_, _, _| panic!("erase verification resumed sharing"),
        );
    }

    #[test]
    fn registration_capacity_retries_same_key_and_clears_only_obsolete_draft_stop() {
        let app = test_app();
        let key = [29; 80];
        let blob = crypt(&key, true).unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "first", "woods", "2026-12-30T06:00:00Z");
            // Simulate the unreleased fixed-enrollment pilot draft. Upgrading
            // removes its obsolete stop, without touching permission or data.
            a.db.execute_batch("CREATE TABLE share_admission_stop(singleton INTEGER PRIMARY KEY); INSERT INTO share_admission_stop VALUES(1);").unwrap();
            schema(&a.db).unwrap();
            assert!(!a.db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='share_admission_stop')",[], |r|r.get::<_,bool>(0)).unwrap());
            assert_eq!(state(&a.db).unwrap(), 1);
            assert_eq!(credential(&a.db).unwrap(), key);
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM raids", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                1
            );
        }
        let mut back = Retry::default();
        for (code, delay) in [(429, 3600), (503, 120), (409, 60)] {
            if back.next.is_some() {
                tick_with(
                    &app,
                    &mut back,
                    || true,
                    |_, _, _| panic!("retry before server delay"),
                );
            }
            back.next = None; // test advances past backoff
            tick_with(
                &app,
                &mut back,
                || true,
                |path, bearer, body| {
                    assert_eq!(path, "register");
                    assert_eq!(bearer, token(&key));
                    assert_eq!(body.unwrap(), json!({"version":3}));
                    Ok(Reply {
                        code,
                        retry: Some(delay),
                    })
                },
            );
            assert!(back.next.unwrap() > Instant::now() + Duration::from_secs(delay - 1));
            let a = app.lock().unwrap();
            assert_eq!(a.sync, if code == 409 { "error" } else { "limited" });
            assert!(
                !a.db
                    .query_row("SELECT registered FROM share_v3", [], |r| r
                        .get::<_, bool>(0))
                    .unwrap()
            );
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM share_outbox WHERE acked=0", [], |r| r
                    .get::<_, u32>(0))
                    .unwrap(),
                1
            );
        }
        back.next = None;
        tick_with(
            &app,
            &mut back,
            || true,
            |path, bearer, _| {
                assert_eq!(path, "register");
                assert_eq!(bearer, token(&key));
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut back,
            || true,
            |path, bearer, body| {
                assert_eq!(path, "raids");
                assert_eq!(bearer, token(&key));
                assert_eq!(body.unwrap()["raids"].as_array().unwrap().len(), 1);
                reply(204)
            },
        );
        assert_eq!(credential(&app.lock().unwrap().db).unwrap(), key);
    }

    #[test]
    fn receipt_backpressure_keeps_both_raids_unacked_and_honors_server_delay() {
        let app = test_app();
        let blob = crypt(&[42; 80], true).unwrap();
        {
            let mut a = app.lock().unwrap();
            begin_epoch(&mut a.db, 1, Some(&blob)).unwrap();
            add(&a.db, "first", "woods", "2026-12-30T06:00:00Z");
            add(&a.db, "second", "woods", "2026-12-30T06:30:00Z");
        }
        let mut b = Retry::default();
        tick_with(
            &app,
            &mut b,
            || true,
            |path, _, _| {
                assert_eq!(path, "register");
                reply(204)
            },
        );
        tick_with(
            &app,
            &mut b,
            || true,
            |path, _, body| {
                assert_eq!(path, "raids");
                assert_eq!(body.unwrap()["raids"].as_array().unwrap().len(), 2);
                Ok(Reply {
                    code: 429,
                    retry: Some(3600),
                })
            },
        );
        assert!(b.single);
        assert!(b.next.unwrap() > Instant::now() + Duration::from_secs(3599));
        {
            let a = app.lock().unwrap();
            assert_eq!(a.sync, "limited");
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM share_outbox WHERE acked=0", [], |r| r
                    .get::<_, u32>(0))
                    .unwrap(),
                2
            );
        }
        tick_with(
            &app,
            &mut b,
            || true,
            |_, _, _| panic!("retry before server delay"),
        );
        b.next = None; // time advances in this test
        tick_with(
            &app,
            &mut b,
            || true,
            |path, _, body| {
                assert_eq!(path, "raids");
                assert_eq!(body.unwrap()["raids"].as_array().unwrap().len(), 1);
                Ok(Reply {
                    code: 503,
                    retry: Some(120),
                })
            },
        );
        assert!(b.single);
        assert!(b.next.unwrap() > Instant::now() + Duration::from_secs(119));
        {
            let a = app.lock().unwrap();
            assert_eq!(a.sync, "limited");
            assert_eq!(
                a.db.query_row("SELECT count(*) FROM share_outbox WHERE acked=0", [], |r| r
                    .get::<_, u32>(0))
                    .unwrap(),
                2
            );
        }
        b.next = None;
        tick_with(
            &app,
            &mut b,
            || true,
            |_, _, body| {
                assert_eq!(body.unwrap()["raids"].as_array().unwrap().len(), 1);
                reply(204)
            },
        );
        assert_eq!(
            app.lock()
                .unwrap()
                .db
                .query_row("SELECT count(*) FROM share_outbox WHERE acked=0", [], |r| r
                    .get::<_, u32>(0))
                .unwrap(),
            1
        );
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
        db.execute("UPDATE share_choice SET state=1", []).unwrap();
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
        assert_eq!(
            v["day"].as_i64().unwrap(),
            ms("2026-12-29T00:00:00Z").unwrap().div_euclid(86_400_000)
        );
        assert_eq!(v["duration_seconds"], 123);
        assert!(v.get("started_at").is_none());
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
