#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;
mod logs;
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
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::{Duration as ChronoDuration, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;

const SYNC_URL: &str = "https://tarkovstats.ru/api/raids/import";
const TOKEN_ENV: &str = "TARKOV_STATS_APP_TOKEN";

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS raids (
        id TEXT PRIMARY KEY, map TEXT NOT NULL, started_at TEXT NOT NULL,
        ended_at TEXT, reconnects INTEGER NOT NULL, fast_reconnects INTEGER NOT NULL,
        dirty INTEGER NOT NULL DEFAULT 1
    )";

#[derive(Clone, Debug, PartialEq, Serialize)]
struct RaidRow {
    id: String,
    map: String,
    started_at: String,
    ended_at: Option<String>,
    reconnects: u32,
    fast_reconnects: u32,
}

struct App {
    db: Connection,
    demo: bool,
    state: &'static str,
    sync: &'static str,
}

type Shared = Arc<Mutex<App>>;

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
        for raid in raids {
            insert.execute(params![
                raid.id,
                raid.map,
                raid.started_at.to_rfc3339(),
                raid.ended_at.map(|time| time.to_rfc3339()),
                raid.reconnects,
                raid.fast_reconnects
            ])?;
        }
    }
    transaction.commit()
}

fn rows(db: &Connection, pending: bool) -> rusqlite::Result<Vec<RaidRow>> {
    let mut query = db.prepare(if pending {
        "SELECT id,map,started_at,ended_at,reconnects,fast_reconnects FROM raids WHERE dirty=1 ORDER BY started_at LIMIT 100"
    } else {
        "SELECT id,map,started_at,ended_at,reconnects,fast_reconnects FROM raids ORDER BY started_at DESC"
    })?;
    query
        .query_map([], |row| {
            Ok(RaidRow {
                id: row.get(0)?,
                map: row.get(1)?,
                started_at: row.get(2)?,
                ended_at: row.get(3)?,
                reconnects: row.get(4)?,
                fast_reconnects: row.get(5)?,
            })
        })?
        .collect()
}

fn token() -> Option<String> {
    env::var(TOKEN_ENV).ok().filter(|value| {
        (20..=512).contains(&value.len())
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'~' | b'-'))
    })
}

fn upload(token: &str, records: &[RaidRow]) -> io::Result<u16> {
    let folder = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let payload = serde_json::json!({"version":1,"raids":records}).to_string();
    let mut child = Command::new(folder.join("System32/curl.exe"))
        .args([
            "-q",
            "--proto",
            "=https",
            "--connect-timeout",
            "8",
            "--max-time",
            "25",
            "--silent",
            "--output",
            "NUL",
            "--write-out",
            "%{http_code}",
            "--config",
            "-",
        ])
        .env_remove(TOKEN_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let escaped = payload.replace('\\', "\\\\").replace('"', "\\\"");
    let result = child.stdin.take().ok_or_else(|| io::Error::other("stdin"))?.write_all(
        format!("url = \"{SYNC_URL}\"\nheader = \"Authorization: Bearer {token}\"\nheader = \"Content-Type: application/json\"\ndata-binary = \"{escaped}\"\n").as_bytes(),
    );
    let response = child.wait_with_output()?;
    result?;
    if !response.status.success() {
        return Err(io::Error::other("transport"));
    }
    String::from_utf8_lossy(&response.stdout)
        .parse()
        .map_err(io::Error::other)
}

fn tick(data: &Shared, folder: Option<&Path>, sync_token: Option<&str>) {
    let scan = folder.map(logs::scan);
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
    let Some(sync_token) = sync_token else { return };
    let Ok(records) = rows(&app.db, true) else {
        app.sync = "error";
        return;
    };
    if records.is_empty() {
        app.sync = "ok";
        return;
    }
    drop(app);
    let response = upload(sync_token, &records);
    let Ok(mut app) = data.lock() else { return };
    app.sync = match response {
        Ok(200 | 204) => {
            let cleared = (|| -> rusqlite::Result<()> {
                let tx = app.db.transaction()?;
                for record in &records {
                    tx.execute("UPDATE raids SET dirty=0 WHERE id=?1", [&record.id])?;
                }
                tx.commit()
            })();
            if cleared.is_ok() { "ok" } else { "error" }
        }
        Ok(401 | 403) => "auth",
        Ok(404 | 405) => "unavailable",
        _ => "error",
    };
}

fn demo() -> Vec<logs::Raid> {
    let base = Utc::now();
    [
        "streets", "woods", "customs", "woods", "labs", "factory", "customs", "streets",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, map)| {
        let start = base - ChronoDuration::hours(i as i64 * 8 + 1);
        logs::Raid {
            id: format!("demo-{i}"),
            map,
            started_at: start,
            ended_at: (i != 2).then_some(start + ChronoDuration::minutes(11 + i as i64 * 3)),
            reconnects: if i == 0 { 2 } else { 0 },
            fast_reconnects: u32::from(i == 0),
        }
    })
    .collect()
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
    let mut demo_mode = false;
    let mut visible = true;
    let mut watch_game = false;
    let mut folder = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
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
                    "Tarkov Stats App [--logs <folder>] [--lang ru|en] [--demo] [--background] [--watch-game]"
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
        watch_game |= windows::watch_enabled();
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
    db.execute_batch(SCHEMA).map_err(|_| {
        text(
            "Не удалось подготовить журнал.",
            "Could not initialize the journal.",
        )
    })?;
    if demo_mode {
        save(&mut db, demo()).map_err(|_| {
            text(
                "Не удалось загрузить демонстрацию.",
                "Could not load the demo.",
            )
        })?;
    }
    let sync_token = if demo_mode { None } else { token() };
    let data = Arc::new(Mutex::new(App {
        db,
        demo: demo_mode,
        state: if demo_mode { "ready" } else { "loading" },
        sync: if sync_token.is_some() {
            "waiting"
        } else {
            "off"
        },
    }));
    if !demo_mode {
        tokio::spawn(monitor(data.clone(), folder, sync_token, watch_game));
    }
    #[cfg(windows)]
    return desktop::run(data, visible, watch_game && !demo_mode, demo_mode);
    #[cfg(not(windows))]
    Err("Tarkov Stats поддерживает Windows.")
}

async fn monitor(app: Shared, folder: Option<PathBuf>, token: Option<String>, watch_game: bool) {
    const SCAN_INTERVAL: Duration = Duration::from_secs(30);
    let mut last_scan: Option<Instant> = None;
    let mut was_running = false;
    loop {
        #[cfg(windows)]
        let running = !watch_game || windows::game_running();
        #[cfg(not(windows))]
        let running = true;
        if last_scan.is_none()
            || running != was_running
            || running && last_scan.is_some_and(|last| last.elapsed() >= SCAN_INTERVAL)
        {
            let (app, folder, token) = (app.clone(), folder.clone(), token.clone());
            let _ = tokio::task::spawn_blocking(move || {
                tick(&app, folder.as_deref(), token.as_deref())
            })
            .await;
            last_scan = Some(Instant::now());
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
