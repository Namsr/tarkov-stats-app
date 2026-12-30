#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app_auth;
mod arena;
#[cfg(windows)]
mod chime;
mod combat;
#[cfg(windows)]
mod desktop;
mod logs;
#[cfg(windows)]
mod outcomes;
#[cfg(windows)]
mod ranking;
#[cfg(windows)]
mod sync;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::text;
#[cfg(not(windows))]
fn text<'a>(_: &'a str, english: &'a str) -> &'a str {
    english
}

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::{Duration as ChronoDuration, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;

const TOKEN_ENV: &str = "TARKOV_STATS_APP_TOKEN";

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS raids (
        id TEXT PRIMARY KEY, map TEXT NOT NULL, started_at TEXT NOT NULL,
        ended_at TEXT, reconnects INTEGER NOT NULL, fast_reconnects INTEGER NOT NULL,
        dirty INTEGER NOT NULL DEFAULT 1
    );
    CREATE TABLE IF NOT EXISTS raid_party(id TEXT PRIMARY KEY REFERENCES raids(id), in_party INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS network_ends (
        id TEXT PRIMARY KEY REFERENCES raids(id), estimated_end TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS raid_metrics(
        id TEXT PRIMARY KEY REFERENCES raids(id), mode TEXT, preparation INTEGER,
        rtt REAL, sent INTEGER, received INTEGER, reconnects INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS excluded_raids(id TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS raid_screen(id TEXT PRIMARY KEY REFERENCES raids(id), role TEXT, seconds INTEGER);
    CREATE TABLE IF NOT EXISTS raid_combat(id TEXT PRIMARY KEY REFERENCES raids(id), data TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS outcomes(id TEXT PRIMARY KEY REFERENCES raids(id), outcome TEXT NOT NULL)";

#[derive(Clone, Debug, PartialEq, Serialize)]
struct RaidRow {
    id: String,
    map: String,
    started_at: String,
    ended_at: Option<String>,
    #[serde(skip)]
    estimated_end: Option<String>,
    #[serde(skip)]
    outcome: Option<String>,
    #[serde(skip)]
    role: Option<String>,
    #[serde(skip)]
    screen_seconds: Option<u32>,
    #[serde(skip)]
    mode: Option<String>,
    #[serde(skip)]
    in_party: Option<bool>,
    #[serde(skip)]
    preparation: Option<i64>,
    #[serde(skip)]
    network: Option<(f64, u32, u32)>,
    #[serde(skip)]
    arena: Option<arena::Match>,
    #[serde(skip)]
    combat: Option<combat::Stats>,
    reconnects: u32,
    fast_reconnects: u32,
}

struct App {
    arena: Vec<RaidRow>,
    db: Connection,
    demo: bool,
    state: &'static str,
    sync: &'static str,
}

type Shared = Arc<Mutex<App>>;

// A pre-existing journal keeps its original import policy. A new one gets a
// durable watermark before any monitor, OCR worker or Arena reader starts.
static IMPORT_START: std::sync::OnceLock<chrono::DateTime<Utc>> = std::sync::OnceLock::new();
fn initialize_journal(
    db: &mut Connection,
    now: chrono::DateTime<Utc>,
) -> rusqlite::Result<Option<chrono::DateTime<Utc>>> {
    use rusqlite::OptionalExtension;
    let tx = db.transaction()?;
    let existing: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='raids')",
        [],
        |row| row.get(0),
    )?;
    tx.execute_batch(SCHEMA)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS import_start (singleton INTEGER PRIMARY KEY CHECK(singleton=1), utc_ms INTEGER NOT NULL)")?;
    if !existing {
        tx.execute(
            "INSERT OR IGNORE INTO import_start VALUES(1,?1)",
            [now.timestamp_millis()],
        )?;
    }
    let time: Option<i64> = tx
        .query_row(
            "SELECT utc_ms FROM import_start WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    tx.commit()?;
    time.map(|v| {
        chrono::DateTime::from_timestamp_millis(v)
            .ok_or(rusqlite::Error::IntegralValueOutOfRange(0, v))
    })
    .transpose()
}
fn save(db: &mut Connection, raids: Vec<logs::Raid>) -> rusqlite::Result<()> {
    let transaction = db.transaction()?;
    {
        let mut insert = transaction.prepare_cached(
            "INSERT INTO raids (id,map,started_at,ended_at,reconnects,fast_reconnects)
             VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET
               ended_at=coalesce(raids.ended_at,excluded.ended_at),
               reconnects=max(raids.reconnects,excluded.reconnects),
               fast_reconnects=max(raids.fast_reconnects,excluded.fast_reconnects), dirty=1
             WHERE (raids.ended_at IS NULL AND excluded.ended_at IS NOT NULL)
                OR excluded.reconnects>raids.reconnects
                OR excluded.fast_reconnects>raids.fast_reconnects",
        )?;
        let mut estimate = transaction.prepare_cached(
            "INSERT INTO network_ends(id,estimated_end)
             SELECT id,?2 FROM raids WHERE id=?1 AND ended_at IS NULL AND reconnects=?3
             ON CONFLICT(id) DO UPDATE SET estimated_end=excluded.estimated_end
             WHERE estimated_end<>excluded.estimated_end",
        )?;
        let mut clear = transaction.prepare_cached("DELETE FROM network_ends WHERE id=?1")?;
        let mut metrics=transaction.prepare_cached(
            "INSERT INTO raid_metrics VALUES(?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(id) DO UPDATE SET mode=coalesce(excluded.mode,mode),
             preparation=coalesce(excluded.preparation,preparation),
             rtt=excluded.rtt,sent=excluded.sent,received=excluded.received,reconnects=excluded.reconnects
             WHERE excluded.reconnects>reconnects OR (excluded.reconnects=reconnects AND
             ((excluded.rtt IS NOT NULL AND (excluded.rtt IS NOT rtt OR excluded.sent IS NOT sent OR excluded.received IS NOT received)) OR
              (rtt IS NULL AND (excluded.mode IS NOT NULL AND mode IS NULL OR excluded.preparation IS NOT NULL AND preparation IS NULL))))"
        )?;
        let mut party=transaction.prepare_cached("INSERT INTO raid_party VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET in_party=excluded.in_party WHERE in_party<>excluded.in_party")?;
        for raid in raids {
            if IMPORT_START
                .get()
                .is_some_and(|start| raid.started_at < *start)
            {
                continue;
            }
            let changed = insert.execute(params![
                raid.id,
                raid.map,
                raid.started_at.to_rfc3339(),
                raid.ended_at.map(|time| time.to_rfc3339()),
                raid.reconnects,
                raid.fast_reconnects
            ])?;
            let m = raid.metrics;
            if let Some(v) = m.in_party {
                party.execute(params![raid.id, v])?;
            }
            metrics.execute(params![
                raid.id,
                m.mode,
                m.preparation,
                m.network.map(|v| v.0),
                m.network.map(|v| v.1),
                m.network.map(|v| v.2),
                raid.reconnects
            ])?;
            if let Some(end) = raid.estimated_end {
                estimate.execute(params![raid.id, end.to_rfc3339(), raid.reconnects])?;
            } else if changed > 0 {
                clear.execute([raid.id])?;
            }
        }
    }
    transaction.commit()
}

fn rows(db: &Connection, pending: bool) -> rusqlite::Result<Vec<RaidRow>> {
    rows_selected(db, pending, false)
}
fn rows_selected(db: &Connection, pending: bool, sharing: bool) -> rusqlite::Result<Vec<RaidRow>> {
    let mut query = db.prepare(if sharing {
        "SELECT id,map,started_at,ended_at,raids.reconnects,fast_reconnects,estimated_end,outcome,mode,preparation,rtt,sent,received,raid_combat.data,role,seconds,in_party FROM raids LEFT JOIN raid_party USING(id) LEFT JOIN raid_screen USING(id) LEFT JOIN raid_combat USING(id) LEFT JOIN network_ends USING(id) LEFT JOIN outcomes USING(id) LEFT JOIN raid_metrics USING(id) WHERE id IN (SELECT id FROM share_changed ORDER BY id LIMIT 250) AND id NOT IN (SELECT id FROM excluded_raids) ORDER BY started_at"
    } else if pending {
        "SELECT id,map,started_at,ended_at,reconnects,fast_reconnects,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL FROM raids WHERE dirty=1 AND id NOT IN (SELECT id FROM excluded_raids) ORDER BY started_at LIMIT 100"
    } else {
        "SELECT id,map,started_at,ended_at,raids.reconnects,fast_reconnects,estimated_end,outcome,mode,preparation,rtt,sent,received,raid_combat.data,role,seconds,in_party FROM raids LEFT JOIN raid_party USING(id) LEFT JOIN raid_screen USING(id) LEFT JOIN raid_combat USING(id) LEFT JOIN network_ends USING(id) LEFT JOIN outcomes USING(id) LEFT JOIN raid_metrics USING(id) WHERE id NOT IN (SELECT id FROM excluded_raids) ORDER BY started_at DESC"
    })?;
    query
        .query_map([], |row| {
            Ok(RaidRow {
                id: row.get(0)?,
                map: row.get(1)?,
                started_at: row.get(2)?,
                ended_at: row.get(3)?,
                estimated_end: row.get(6)?,
                outcome: row.get(7)?,
                role: row.get(14)?,
                screen_seconds: row.get(15)?,
                combat: row
                    .get::<_, Option<String>>(13)?
                    .and_then(|s| serde_json::from_str::<combat::Stats>(&s).ok())
                    .map(|mut stats| {
                        stats.resolve_npcs();
                        stats
                    }),
                mode: row.get(8)?,
                in_party: row.get(16)?,
                preparation: row.get(9)?,
                arena: None,
                network: match row.get::<_, Option<f64>>(10)? {
                    Some(rtt) => Some((rtt, row.get(11)?, row.get(12)?)),
                    None => None,
                },
                reconnects: row.get(4)?,
                fast_reconnects: row.get(5)?,
            })
        })?
        .collect()
}

fn tick(data: &Shared, folder: Option<&Path>) {
    #[cfg(windows)]
    let mut processed = Vec::new();
    let scan = folder.map(|root| {
        #[cfg(windows)]
        if windows::cleanup_enabled() && !windows::game_running() {
            let minimum_age = Duration::from_secs(u64::from(windows::retention_days()) * 86_400);
            return logs::scan_files(root, |file, metadata| {
                if let Ok(modified) = metadata.modified()
                    && modified.elapsed().is_ok_and(|age| age >= minimum_age)
                {
                    processed.push((file.path(), modified, metadata.len()));
                }
            });
        }
        logs::scan(root)
    });
    let Ok(mut app) = data.lock() else { return };
    app.state = match scan {
        Some(Ok(raids)) => {
            if save(&mut app.db, raids).is_ok() {
                "ready"
            } else {
                "error"
            }
        }
        Some(_) => "error",
        None => "path",
    };
    #[cfg(windows)]
    if app.state == "ready"
        && !processed.is_empty()
        && windows::cleanup_enabled()
        && !windows::game_running()
    {
        if let Some(root) = folder.and_then(|folder| folder.canonicalize().ok()) {
            for (file, modified, length) in processed {
                if windows::unchanged_log_under(&root, &file, modified, length)
                    && fs::remove_file(file).is_err()
                {
                    app.state = "cleanup";
                }
            }
        }
    }
    drop(app);
}

fn demo() -> Vec<logs::Raid> {
    let base = Utc::now();
    let maps = [
        "streets", "woods", "customs", "woods", "labs", "factory", "customs", "streets",
    ];
    let recent = maps.into_iter().enumerate().map(|(i, map)| {
        let start = base - ChronoDuration::hours(i as i64 * 8 + 1);
        logs::Raid {
            id: format!("demo-{i}"),
            map,
            started_at: start,
            estimated_end: None,
            metrics: logs::Metrics {
                in_party: Some(i % 2 == 0),
                ..Default::default()
            },
            ended_at: (i != 2).then_some(start + ChronoDuration::minutes(11 + i as i64 * 3)),
            reconnects: if i == 0 { 2 } else { 0 },
            fast_reconnects: u32::from(i == 0),
        }
    });
    let older = (4_i64..90)
        .filter(|day| (day * 17 + 3) % 31 < 12)
        .flat_map(|day| (0..=day % 5).map(move |raid| (day, raid)))
        .map(|(day, raid)| {
            let start = base - ChronoDuration::days(day) - ChronoDuration::minutes(raid * 41);
            logs::Raid {
                id: format!("demo-{day}-{raid}"),
                map: maps[((day * 3 + raid * 5) as usize) % maps.len()],
                started_at: start,
                estimated_end: None,
                metrics: logs::Metrics::default(),
                ended_at: Some(start + ChronoDuration::minutes(12 + (day + raid * 7) % 28)),
                reconnects: 0,
                fast_reconnects: 0,
            }
        });
    recent.chain(older).collect()
}

#[tokio::main]
async fn main() {
    if let Err(error) = run() {
        eprintln!("Tarkov Stats: {error}");
        #[cfg(all(windows, not(debug_assertions)))]
        if !env::args_os().any(|arg| arg == "--background" || arg == "--watch-game") {
            windows::show_error(error);
        }
        std::process::exit(1);
    }
}

fn run() -> Result<(), &'static str> {
    let mut initialize_only = false;
    let mut demo_mode = false;
    let mut preview = None;
    let mut arena_root = None;
    let mut visible = true;
    let mut watch_game = false;
    let mut folder = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--request-borderless") => {
                if !windows::request_borderless() || !windows::save_borderless(true) {
                    return Err(text(
                        "Windows не разрешила убрать рамку. Нужен пакет с разрешением graphicsCaptureWithoutBorder и согласие пользователя.",
                        "Windows did not grant borderless capture. A package with graphicsCaptureWithoutBorder and user approval are required.",
                    ));
                }
                return Ok(());
            }
            Some("--arena-logs") => {
                arena_root = Some(PathBuf::from(args.next().ok_or("Missing Arena log path")?))
            }
            Some("--preview-logs") => {
                preview = Some(PathBuf::from(
                    args.next()
                        .ok_or(text("Укажите папку Logs.", "Specify the Logs folder."))?,
                ));
                demo_mode = true;
            }
            Some("--initialize-journal") => initialize_only = true,
            Some("--demo") => demo_mode = true,
            Some("--background" | "--no-browser") => visible = false,
            Some("--watch-game") => {
                watch_game = true;
                visible = false;
            }
            #[cfg(windows)]
            Some("--lang") => match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
                Some("en") => windows::set_english(true),
                Some("ru") => windows::set_english(false),
                _ => {
                    return Err(text(
                        "Укажите ru или en после --lang.",
                        "Specify ru or en after --lang.",
                    ));
                }
            },
            Some("--logs") => {
                folder = Some(PathBuf::from(args.next().ok_or(text(
                    "Укажите папку после --logs.",
                    "Specify a folder after --logs.",
                ))?))
            }
            Some("--help" | "-h") => {
                println!(
                    "Tarkov Stats App [--logs <folder>] [--arena-logs <folder>] [--lang ru|en] [--demo | --preview-logs <folder>] [--background] [--watch-game]"
                );
                return Ok(());
            }
            _ => {
                return Err(text(
                    "Неизвестный параметр. Используйте --help.",
                    "Unknown argument. Use --help.",
                ));
            }
        }
    }
    #[cfg(windows)]
    if watch_game && !demo_mode && windows::watch_preference() == Some(false) {
        return Ok(());
    }
    #[cfg(windows)]
    let _instance = match windows::instance(demo_mode)? {
        Some(handle) => handle,
        None => {
            if visible && !demo_mode {
                desktop::activate();
            }
            return Ok(());
        }
    };
    #[cfg(windows)]
    {
        folder = folder.or_else(windows::logs_folder);
        watch_game |= windows::watch_preference().unwrap_or(false);
    }
    folder = folder.or_else(|| {
        [
            r"C:\SteamLibrary\steamapps\common\Escape from Tarkov\build\Logs",
            r"C:\Program Files (x86)\Steam\steamapps\common\Escape from Tarkov\build\Logs",
            r"C:\Battlestate Games\Escape from Tarkov\Logs",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_dir())
    });
    let mut db = if demo_mode {
        Connection::open_in_memory()
    } else {
        let store = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or(text(
                "Папка LOCALAPPDATA недоступна.",
                "The LOCALAPPDATA folder is unavailable.",
            ))?
            .join("TarkovStatsApp");
        fs::create_dir_all(&store).map_err(|_| {
            text(
                "Не удалось создать папку приложения.",
                "Could not create the application folder.",
            )
        })?;
        Connection::open(store.join("journal.db"))
    }
    .map_err(|_| text("Не удалось открыть журнал.", "Could not open the journal."))?;
    let start = initialize_journal(&mut db, Utc::now()).map_err(|_| {
        text(
            "Не удалось подготовить журнал.",
            "Could not initialize the journal.",
        )
    })?;
    // Setup records the first import boundary even if the journal stays closed.
    if initialize_only {
        return Ok(());
    }
    if !demo_mode
        && preview.is_none()
        && let Some(start) = start
    {
        IMPORT_START
            .set(start)
            .map_err(|_| "Journal already initialized")?;
    }
    let previewing = preview.is_some();
    if let Some(path) = preview {
        let raids =
            logs::scan(&path).map_err(|_| text("Ошибка чтения логов.", "Could not read logs."))?;
        save(&mut db, raids).map_err(|_| text("Ошибка предпросмотра.", "Preview failed."))?;
    } else if demo_mode {
        save(&mut db, demo()).and_then(|_|db.execute_batch(
            "INSERT INTO outcomes VALUES ('demo-0','survived'),('demo-1','killed'),('demo-3','runner'),('demo-4','missing'),('demo-5','left');
  INSERT INTO raid_screen SELECT id,CASE WHEN rowid%3=2 THEN 'scav' ELSE 'pmc' END,CASE WHEN id='demo-0' THEN 618 END FROM raids;
  UPDATE raid_metrics SET mode=CASE rowid%3 WHEN 0 THEN 'Regular' WHEN 1 THEN 'PvpSeason' ELSE 'Pve' END;
             INSERT INTO outcomes SELECT id, CASE
               WHEN CAST(substr(id,6, instr(substr(id,6),'-')-1) AS INTEGER)%3=0 THEN 'survived'
               WHEN CAST(substr(id,6, instr(substr(id,6),'-')-1) AS INTEGER)%3=1 THEN 'killed'
               WHEN substr(id,-1) IN ('1','3') THEN 'killed' ELSE 'survived' END
             FROM raids WHERE id LIKE 'demo-%-%' AND id NOT LIKE 'demo-1_-%'"
        )).and_then(|_| {
             let stats= combat::Stats{kills:Some(2),shots:Some(17),hits:Some(6),damage:Some(324),xp:Some(7865),pmc_level:Some(23),headshots:Some(1),
             progress:Some(combat::Progress{level:23,total:685693,remaining:55457,before_bp:2539,after_bp:3465}),
             xp_parts:[("combat",2782),("eliminations",1530),("headshots",962),("streak",252),("heavy_damage",38),("exploration",300),("exit",300),("healing",248),("treatment",166),("food",13),("bonus_pct",12)].into_iter().map(|(k,v)|(k.to_owned(),v)).collect(),
             victims:vec!["BEAR".into(),"SCAV".into()],
             details:[("North_7",164,"head","4"),("Степан Тихий",500,"right_arm","7.9")].into_iter().enumerate().map(|(i,(name,time,hit,distance))|combat::Kill{index:i as u32+1,faction:None,npc_id:None,name:Some(name.into()),weapon:Some("HK 417A2".into()),elapsed:Some(time),hit:Some(hit.into()),distance:Some(distance.into())}).collect(),..Default::default()};
             for (id, sample) in [
                 ("demo-5", combat::Stats { kills: Some(0), ..Default::default() }),
                 ("demo-1", combat::Stats { kills: Some(3), ..Default::default() }),
                 ("demo-3", combat::Stats { kills: Some(4), victims: vec!["SCAV".into()], ..Default::default() }),
                 ("demo-4", combat::Stats { kills: Some(2), victims: vec!["SCAV".into(), "BOSS".into()], ..Default::default() }),
             ] {
                 db.execute("INSERT INTO raid_combat VALUES (?1,?2)", params![id, serde_json::to_string(&sample).unwrap()])?;
             }
             db.execute("INSERT INTO raid_combat VALUES ('demo-0',?1)",[serde_json::to_string(&stats).unwrap()])
         }).map_err(|_| {
            text(
                "Не удалось загрузить демонстрацию.",
                "Could not load the demo.",
            )
        })?;
    }
    #[cfg(windows)]
    sync::schema(&db).map_err(|_| "Could not initialize sharing")?;
    let data = Arc::new(Mutex::new(App {
        arena: arena_root
            .as_deref()
            .map(arena::scan)
            .transpose()
            .map_err(|_| text("Ошибка чтения логов Arena", "Cannot read Arena logs"))?
            .unwrap_or_default(),
        db,
        demo: demo_mode,
        state: if previewing {
            "preview"
        } else if demo_mode {
            "ready"
        } else {
            "loading"
        },
        sync: "off",
    }));
    #[cfg(windows)]
    let _watcher = if demo_mode {
        None
    } else {
        folder
            .clone()
            .map(|root| outcomes::start(data.clone(), root))
    };
    if !demo_mode {
        tokio::spawn(monitor(data.clone(), folder, watch_game));
    }
    #[cfg(windows)]
    return desktop::run(data, visible, watch_game && !demo_mode, demo_mode);
    #[cfg(not(windows))]
    Err("Tarkov Stats поддерживает Windows.")
}

async fn monitor(app: Shared, folder: Option<PathBuf>, watch_game: bool) {
    const SCAN_INTERVAL: Duration = Duration::from_secs(30);
    let mut last_scan: Option<Instant> = None;
    #[cfg(windows)]
    let mut last_sync: Option<Instant> = None;
    let mut was_running = false;
    loop {
        #[cfg(windows)]
        let watch_game = windows::watch_preference().unwrap_or(watch_game);
        #[cfg(windows)]
        let running = !watch_game || windows::game_running();
        #[cfg(not(windows))]
        let running = true;
        if last_scan.is_none()
            || running != was_running
            || running && last_scan.is_some_and(|last| last.elapsed() >= SCAN_INTERVAL)
        {
            let (app, folder) = (app.clone(), folder.clone());
            let _ = tokio::task::spawn_blocking(move || tick(&app, folder.as_deref())).await;
            last_scan = Some(Instant::now());
        }
        #[cfg(windows)]
        if last_sync.is_none_or(|last| last.elapsed() >= SCAN_INTERVAL) {
            let data = app.clone();
            let _ = tokio::task::spawn_blocking(move || sync::tick(&data)).await;
            last_sync = Some(Instant::now());
        }
        was_running = running;
        tokio::time::sleep(if watch_game {
            Duration::from_secs(5)
        } else {
            SCAN_INTERVAL
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_tests_stay_out_of_history_and_upload_after_rescan() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let raids = demo().into_iter().take(2).collect::<Vec<_>>();
        save(&mut db, raids.clone()).unwrap();
        db.execute("INSERT INTO excluded_raids VALUES(?1)", [&raids[0].id])
            .unwrap();
        save(&mut db, raids.clone()).unwrap();
        for pending in [false, true] {
            let visible = rows(&db, pending).unwrap();
            assert!(visible.iter().all(|r| r.id != raids[0].id));
            assert!(visible.iter().any(|r| r.id == raids[1].id));
        }
    }

    #[test]
    fn estimates_are_local_and_yield_to_reconnects_and_notifications() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let mut raid = demo().remove(2);
        raid.metrics.network = Some((22.8, 100, 101));
        save(&mut db, vec![raid.clone()]).unwrap();
        raid.metrics.network = Some((22.8, 105, 107));
        raid.estimated_end = Some(raid.started_at + ChronoDuration::minutes(2));
        save(&mut db, vec![raid.clone()]).unwrap();
        assert!(rows(&db, false).unwrap()[0].estimated_end.is_some());
        db.execute("INSERT INTO outcomes VALUES (?1,'survived')", [&raid.id])
            .unwrap();
        assert_eq!(
            rows(&db, false).unwrap()[0].outcome.as_deref(),
            Some("survived")
        );
        db.execute(
            "INSERT INTO raid_combat VALUES(?1,?2)",
            [
                raid.id.clone(),
                serde_json::to_string(&combat::Stats {
                    shots: Some(55),
                    ..Default::default()
                })
                .unwrap(),
            ],
        )
        .unwrap();
        assert_eq!(
            rows(&db, false).unwrap()[0].combat.as_ref().unwrap().shots,
            Some(55)
        );
        assert!(
            serde_json::to_value(&rows(&db, false).unwrap()[0])
                .unwrap()
                .get("combat")
                .is_none()
        );
        db.execute("INSERT INTO raid_screen VALUES (?1,'scav',85)", [&raid.id])
            .unwrap();
        let local = rows(&db, false).unwrap().remove(0);
        assert_eq!(local.role.as_deref(), Some("scav"));
        assert_eq!(local.screen_seconds, Some(85));
        let payload = serde_json::to_value(&rows(&db, true).unwrap()[0]).unwrap();
        assert!(payload["ended_at"].is_null());
        assert!(payload.get("estimated_end").is_none());
        assert!(payload.get("outcome").is_none());
        assert_eq!(payload.as_object().unwrap().len(), 6);
        assert_eq!(rows(&db, false).unwrap()[0].network, raid.metrics.network);
        let old = raid.clone();
        raid.reconnects += 1;
        raid.metrics.network = None;
        raid.estimated_end = None;
        save(&mut db, vec![raid.clone(), old]).unwrap();
        assert_eq!(rows(&db, false).unwrap()[0].network, None);
        assert!(rows(&db, false).unwrap()[0].estimated_end.is_none());
        raid.estimated_end = Some(raid.started_at + ChronoDuration::minutes(6));
        let estimate = raid.clone();
        raid.ended_at = Some(raid.estimated_end.take().unwrap() - ChronoDuration::seconds(1));
        save(&mut db, vec![estimate.clone(), raid.clone(), estimate]).unwrap();
        let result = rows(&db, false).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].ended_at, raid.ended_at.map(|t| t.to_rfc3339()));
        assert!(result[0].estimated_end.is_none());
    }
}

#[test]
fn fresh_import_boundary_survives_restart_and_leaves_existing_history_alone() {
    let now = Utc::now();
    let mut db = Connection::open_in_memory().unwrap();
    let since = initialize_journal(&mut db, now).unwrap().unwrap();
    assert_eq!(since.timestamp_millis(), now.timestamp_millis());
    assert_eq!(
        initialize_journal(&mut db, now + ChronoDuration::days(1)).unwrap(),
        Some(since)
    );
    let mut old = Connection::open_in_memory().unwrap();
    old.execute_batch(SCHEMA).unwrap();
    save(&mut old, demo()).unwrap();
    let count = rows(&old, false).unwrap().len();
    assert!(initialize_journal(&mut old, now).unwrap().is_none());
    assert_eq!(rows(&old, false).unwrap().len(), count);
}
