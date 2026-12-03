#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod logs;
#[cfg(windows)]
mod windows;

use std::{
    env, fs,
    io::{self, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse},
    routing::{get, post},
};
use chrono::{Duration as ChronoDuration, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;

const PORT: u16 = 47685;
const URL: &str = "http://127.0.0.1:47685";
const SYNC_URL: &str = "https://tarkovstats.ru/api/raids/import";
const TOKEN_ENV: &str = "TARKOV_STATS_APP_TOKEN";

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS raids (
        id TEXT PRIMARY KEY, map TEXT NOT NULL, started_at TEXT NOT NULL,
        ended_at TEXT, reconnects INTEGER NOT NULL, fast_reconnects INTEGER NOT NULL,
        dirty INTEGER NOT NULL DEFAULT 1
    )";

#[derive(Serialize)]
struct Journal {
    demo: bool,
    state: &'static str,
    sync: &'static str,
    pending: u32,
    raids: Vec<serde_json::Value>,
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

fn rows(db: &Connection, pending: bool) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut query = db.prepare(if pending {
        "SELECT id,map,started_at,ended_at,reconnects,fast_reconnects FROM raids WHERE dirty=1 ORDER BY started_at LIMIT 100"
    } else {
        "SELECT id,map,started_at,ended_at,reconnects,fast_reconnects FROM raids ORDER BY started_at DESC"
    })?;
    query
        .query_map([], |row| {
            Ok(serde_json::json!({
                "id":row.get::<_, String>(0)?, "map":row.get::<_,String>(1)?,
                "started_at":row.get::<_,String>(2)?, "ended_at":row.get::<_,Option<String>>(3)?,
                "reconnects":row.get::<_,u32>(4)?, "fast_reconnects":row.get::<_,u32>(5)?,
            }))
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

fn upload(token: &str, records: &[serde_json::Value]) -> io::Result<u16> {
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
                    tx.execute(
                        "UPDATE raids SET dirty=0 WHERE id=?1",
                        [record["id"].as_str()],
                    )?;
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

fn local(headers: &HeaderMap) -> bool {
    headers.get("host").and_then(|value| value.to_str().ok()) == Some("127.0.0.1:47685")
        && headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            != Some("cross-site")
}

async fn home(headers: HeaderMap) -> impl IntoResponse {
    if !local(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    ([
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("content-security-policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'"),
    ], Html(include_str!("index.html"))).into_response()
}

async fn journal(State(data): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !local(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(app) = data.lock() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (Ok(raids), Ok(pending)) = (
        rows(&app.db, false),
        app.db
            .query_row("SELECT count(*) FROM raids WHERE dirty=1", [], |row| {
                row.get(0)
            }),
    ) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [("cache-control", "no-store")],
        axum::Json(Journal {
            demo: app.demo,
            raids,
            pending,
            state: app.state,
            sync: app.sync,
        }),
    )
        .into_response()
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
    if let Err(error) = run().await {
        eprintln!("Tarkov Stats: {error}");
        #[cfg(all(windows, not(debug_assertions)))]
        if !env::args_os().any(|arg| arg == "--no-browser" || arg == "--watch-game") {
            windows::show_error(error);
        }
        std::process::exit(1);
    }
}

async fn run() -> Result<(), &'static str> {
    let mut demo_mode = false;
    let mut browser = true;
    let mut watch_game = false;
    let mut folder = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--demo") => demo_mode = true,
            Some("--no-browser") => browser = false,
            Some("--watch-game") => {
                watch_game = true;
                browser = false;
            }
            Some("--logs") => {
                folder = Some(PathBuf::from(
                    args.next().ok_or("Укажите папку после --logs.")?,
                ))
            }
            Some("--help" | "-h") => {
                println!(
                    "Tarkov Stats App [--logs <папка>] [--demo] [--no-browser] [--watch-game]"
                );
                return Ok(());
            }
            _ => return Err("Неизвестный параметр. Используйте --help."),
        }
    }
    #[cfg(windows)]
    let _instance = match windows::instance()? {
        Some(handle) => handle,
        None => {
            if browser && !demo_mode {
                open_browser();
            }
            return Ok(());
        }
    };
    #[cfg(windows)]
    {
        folder = folder.or_else(windows::logs_folder);
        watch_game |= windows::watch_enabled();
    }
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
        .await
        .map_err(|_| "Порт 47685 уже занят или недоступен. Проверьте, запущено ли приложение.")?;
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
            .ok_or("Папка LOCALAPPDATA недоступна.")?
            .join("TarkovStatsApp");
        fs::create_dir_all(&store).map_err(|_| "Не удалось создать папку приложения.")?;
        Connection::open(store.join("journal.db"))
    }
    .map_err(|_| "Не удалось открыть журнал.")?;
    db.execute_batch(SCHEMA)
        .map_err(|_| "Не удалось подготовить журнал.")?;
    if demo_mode {
        save(&mut db, demo()).map_err(|_| "Не удалось загрузить демонстрацию.")?;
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
    let stop = Arc::new(tokio::sync::Notify::new());
    let signal = stop.clone();
    if browser {
        open_browser();
    }
    println!("Tarkov Stats открыт по адресу {URL}.");
    axum::serve(
        listener,
        Router::new()
            .route("/", get(home))
            .route("/journal", get(journal))
            .route(
                "/stop",
                post(move |headers: HeaderMap| async move {
                    if !local(&headers)
                        || headers
                            .get("x-tarkovstats-action")
                            .and_then(|v| v.to_str().ok())
                            != Some("stop")
                    {
                        return StatusCode::FORBIDDEN;
                    }
                    signal.notify_one();
                    StatusCode::NO_CONTENT
                }),
            )
            .with_state(data),
    )
    .with_graceful_shutdown(async move { stop.notified().await })
    .await
    .map_err(|_| "Локальный журнал остановлен.")
}

fn open_browser() {
    #[cfg(windows)]
    let _ = Command::new("explorer.exe")
        .arg(URL)
        .env_remove(TOKEN_ENV)
        .spawn();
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
