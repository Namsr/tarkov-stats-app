/* Native optional account connection. The telemetry bearer never enters this flow.
Browser-side Google OAuth stays at TarkovStats, and the APP gets an independent
read-only session after the HTTPS polling/PKCE exchange. */
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::os::windows::process::CommandExt;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

const BASE: &str = "https://tarkovstats.ru";
const PREFIX: &str = "/api/app/v2/auth/";
const FILE: &str = "app-auth-v2.bin";
const CREATE_NO_WINDOW: u32 = 0x08000000;
static BUSY: AtomicBool = AtomicBool::new(false);
static DISPLAY: Mutex<String> = Mutex::new(String::new());
static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();

#[derive(Clone, Deserialize, Serialize)]
struct Session {
    token: String,
    name: String,
    expires_at: u64,
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn token_valid(value: &str) -> bool {
    value.starts_with("app2_")
        && (25..=256).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("TarkovStatsApp")
            .join(FILE),
    )
}
fn session_valid(s: &Session) -> bool {
    token_valid(&s.token)
        && s.expires_at > unix_seconds()
        && s.expires_at <= unix_seconds().saturating_add(86_400)
}
fn load_session() -> Option<Session> {
    let path = path()?;
    if fs::metadata(&path).ok()?.len() > 8192 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let plain = crate::sync::crypt(&bytes, false).ok()?;
    let s: Session = serde_json::from_slice(&plain).ok()?;
    session_valid(&s).then_some(s)
}
fn session() -> &'static Mutex<Option<Session>> {
    SESSION.get_or_init(|| Mutex::new(load_session()))
}
fn persist(s: &Session) -> io::Result<()> {
    let path = path().ok_or_else(error)?;
    let plain = serde_json::to_vec(s).map_err(|_| error())?;
    let bytes = crate::sync::crypt(&plain, true)?;
    // DPAPI protects the opaque token; a partial file fails closed on restart.
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()
}
fn clear_local() {
    if let Ok(mut s) = session().lock() {
        *s = None
    }
    if let Some(path) = path() {
        let _ = fs::remove_file(path);
    }
}
fn error() -> io::Error {
    io::Error::other("desktop authentication unavailable")
}
fn online() -> bool {
    crate::windows::APP_SERVICES_ENABLED && crate::windows::sync_enabled()
}
fn set_display(text: String) {
    if let Ok(mut s) = DISPLAY.lock() {
        *s = text
    }
}
pub(crate) fn label() -> String {
    if !online() {
        return crate::text("Войти", "Sign in").into();
    }
    if let Ok(s) = DISPLAY.lock() {
        if !s.is_empty() {
            return s.clone();
        }
    }
    if session()
        .lock()
        .ok()
        .and_then(|s| s.as_ref().map(session_valid))
        == Some(true)
    {
        crate::text("Аккаунт", "Account").into()
    } else {
        crate::text("Войти", "Sign in").into()
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn message(window: HWND, content: &str, flags: u32) -> i32 {
    let text = wide(content);
    let title = wide("TarkovStats");
    unsafe { MessageBoxW(window, text.as_ptr(), title.as_ptr(), flags) }
}
fn base64_url(data: &[u8]) -> String {
    const ALPH: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for &b in data {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            s.push(ALPH[((acc >> bits) & 63) as usize] as char);
        }
    }
    if bits > 0 {
        s.push(ALPH[((acc << (6 - bits)) & 63) as usize] as char)
    }
    s
}
fn code_valid(id: &str) -> bool {
    id.len() == 43
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn code_url(id: &str, browser: &str) -> bool {
    code_valid(id)
        && ["https://tarkovstats.ru", "https://tarkovstats.online"]
            .iter()
            .any(|base| browser == format!("{base}{PREFIX}browser?request_id={id}"))
}
fn cfg_quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
fn request(path: &str, token: Option<&str>, body: Option<Value>) -> io::Result<(u16, Value)> {
    if !online()
        || !["start", "poll", "me", "logout"].contains(&path)
        || token.is_some_and(|t| !token_valid(t))
    {
        return Err(error());
    }
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(error)?;
    let mut config = format!("url = \"{BASE}{PREFIX}{path}\"\n");
    if let Some(token) = token {
        config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
    }
    if let Some(body) = body {
        config.push_str(&format!(
            "header = \"Content-Type: application/json\"\ndata-binary = \"{}\"\n",
            cfg_quote(&body.to_string())
        ));
    }
    let mut child = Command::new(root.join("System32/curl.exe"))
        .args([
            "-q",
            "--proto",
            "=https",
            "--connect-timeout",
            "6",
            "--max-time",
            "10",
            "--max-filesize",
            "65536",
            "--silent",
            "--write-out",
            "\n%{http_code}",
            "--config",
            "-",
        ])
        .env_remove("TARKOV_STATS_APP_TOKEN")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = child
        .stdin
        .take()
        .ok_or_else(error)?
        .write_all(config.as_bytes());
    drop(config);
    let reply = child.wait_with_output()?;
    result?;
    if !reply.status.success() || reply.stdout.len() > 65540 {
        return Err(error());
    }
    let (body, status) = reply
        .stdout
        .split_at(reply.stdout.len().checked_sub(4).ok_or_else(error)?);
    if status[0] != b'\n' {
        return Err(error());
    }
    let code = std::str::from_utf8(&status[1..])
        .map_err(|_| error())?
        .parse()
        .map_err(|_| error())?;
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    };
    Ok((code, value))
}
fn open_browser(url: &str) -> io::Result<()> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(error)?;
    Command::new(root.join("explorer.exe"))
        .arg(url)
        .env_remove("TARKOV_STATS_APP_TOKEN")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}
fn clean_name(value: &Value) -> String {
    value["user"]["name"]
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(72)
        .collect()
}
fn sign_in() -> io::Result<()> {
    let mut bytes = [0u8; 32];
    crate::sync::random(&mut bytes)?;
    let verifier = base64_url(&bytes);
    let challenge = base64_url(&Sha256::digest(verifier.as_bytes()));
    let (code, start) = request(
        "start",
        None,
        Some(json!({"version":2,"challenge":challenge})),
    )?;
    if code != 200 {
        return Err(error());
    }
    let id = start["request_id"].as_str().ok_or_else(error)?;
    let url = start["browser_url"].as_str().ok_or_else(error)?;
    let confirm = start["confirmation_code"].as_str().ok_or_else(error)?;
    if !code_url(id, url) || confirm.len() != 8 || !confirm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(error());
    }
    let expiry = start["expires_in"]
        .as_u64()
        .filter(|s| (1..=300).contains(s))
        .ok_or_else(error)?;
    set_display(confirm.to_owned());
    if !online() {
        return Err(error());
    }
    open_browser(url)?;
    let start_time = Instant::now();
    let mut pause = Duration::from_secs(3);
    while online() && start_time.elapsed() < Duration::from_secs(expiry) {
        std::thread::sleep(pause);
        if !online() {
            return Err(error());
        }
        match request(
            "poll",
            None,
            Some(json!({"version":2,"request_id":id,"verifier":verifier})),
        ) {
            Ok((200, body)) => {
                if body["scope"].as_str() != Some("app.profile.read") {
                    return Err(error());
                }
                let token = body["access_token"]
                    .as_str()
                    .filter(|t| token_valid(t))
                    .ok_or_else(error)?
                    .to_owned();
                let expires = body["expires_in"]
                    .as_u64()
                    .filter(|s| (1..=86_400).contains(s))
                    .ok_or_else(error)?;
                let s = Session {
                    token,
                    name: clean_name(&body),
                    expires_at: unix_seconds().saturating_add(expires),
                };
                if !online() {
                    return Err(error());
                }
                // Sign-in remains usable in this run if the local encrypted file fails.
                let _ = persist(&s);
                *session().lock().map_err(|_| error())? = Some(s);
                return Ok(());
            }
            Ok((202, _)) => pause = Duration::from_secs(3),
            Ok((429 | 500 | 502 | 503 | 504, _)) | Err(_) => {
                pause = (pause * 2).min(Duration::from_secs(15));
            }
            _ => return Err(error()),
        }
    }
    Err(error())
}
pub(crate) fn show(window: HWND) {
    if !crate::windows::APP_SERVICES_ENABLED {
        return;
    }
    if !online() {
        message(
            window,
            crate::text(
                "Чтобы войти, сначала подключите приложение к TarkovStats. Вход в Google для обмена данными не обязателен.",
                "Connect the app to TarkovStats before signing in. Google sign-in is optional for sharing.",
            ),
            MB_ICONINFORMATION,
        );
        return;
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    // HWND is owned by the UI and never dereferenced; the worker uses a standalone
    // notification on success/failure. Modal sign-out confirmation stays on UI.
    let current = session()
        .lock()
        .ok()
        .and_then(|s| s.as_ref().filter(|s| session_valid(s)).cloned());
    let sign_out = if let Some(ref s) = current {
        let prompt = format!(
            "{} {}\n{}",
            crate::text("Ваш аккаунт:", "Your account:"),
            s.name,
            crate::text("Выйти?", "Sign out?")
        );
        if message(window, &prompt, MB_YESNO | MB_ICONQUESTION) != IDYES {
            BUSY.store(false, Ordering::Release);
            return;
        }
        true
    } else {
        false
    };
    std::thread::spawn(move || {
        if sign_out {
            let code = current.and_then(|s| {
                request("logout", Some(&s.token), Some(json!({"version":2})))
                    .ok()
                    .map(|p| p.0)
            });
            clear_local();
            if code != Some(204) && online() {
                message(
                    std::ptr::null_mut(),
                    crate::text(
                        "Локальный вход сброшен. Серверная сессия может оставаться активной до истечения срока.",
                        "Signed out on this PC. The server session may remain valid until expiry.",
                    ),
                    MB_ICONWARNING,
                );
            }
        } else {
            set_display(crate::text("Подключаем…", "Connecting…").into());
            if sign_in().is_err() && online() {
                message(
                    std::ptr::null_mut(),
                    crate::text(
                        "Не удалось завершить вход. Повторите попытку.",
                        "Could not finish sign-in. Please try again.",
                    ),
                    MB_ICONWARNING,
                );
            }
        }
        set_display(String::new());
        BUSY.store(false, Ordering::Release);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_account_entry_and_http_are_noops() {
        assert!(!crate::windows::APP_SERVICES_ENABLED);
        show(std::ptr::null_mut());
        assert!(!online());
        assert!(request("start", None, Some(json!({"version":2}))).is_err());
        assert!(!BUSY.load(Ordering::Acquire));
    }

    #[test]
    fn pkce_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            base64_url(&Sha256::digest(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
    #[test]
    fn browser_callback_cannot_redirect_to_untrusted_host() {
        let id = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ";
        assert!(code_url(
            id,
            &format!("https://tarkovstats.ru{PREFIX}browser?request_id={id}")
        ));
        assert!(!code_url(
            id,
            &format!("https://evil.example{PREFIX}browser?request_id={id}")
        ));
        assert!(!code_url(
            id,
            &format!(
                "https://tarkovstats.ru{PREFIX}browser?request_id={id}&next=https://evil.example"
            )
        ));
        assert!(!token_valid("app2_abc\nheader"));
    }
}
