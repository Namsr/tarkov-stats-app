//! Public stable releases only. No account data or credentials are sent.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread::JoinHandle,
};
pub(super) const UPDATE: u16 = 180;
pub(super) const AUTO_UPDATE: u16 = 185;
pub(super) const CHECK_UPDATE: u16 = 186;
const API: &str = "https://api.github.com/repos/Namsr/tarkov-stats-app/releases/latest";
const ROOT: &str = "https://github.com/Namsr/tarkov-stats-app/releases/download";
const SETUP: &str = "TarkovStatsSetup.exe";
const LIMIT: u64 = 128 * 1024 * 1024;
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
    state: String,
}
#[derive(Clone, Debug)]
struct Package {
    tag: String,
    size: u64,
    hash: String,
}
impl Package {
    fn url(&self) -> String {
        format!("{ROOT}/{}/{SETUP}", self.tag)
    }
}
#[derive(Debug, PartialEq)]
enum Failure {
    NoRelease,
    Network,
    Invalid,
    Install,
}
type Result<T> = std::result::Result<T, Failure>;
fn version(v: &str) -> Result<[u32; 3]> {
    let mut parts = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut n = [0; 3];
    for i in &mut n {
        let s = parts.next().ok_or(Failure::Invalid)?;
        if !s.bytes().all(|b| b.is_ascii_digit()) || s.len() > 1 && s.starts_with('0') {
            return Err(Failure::Invalid);
        }
        *i = s.parse().map_err(|_| Failure::Invalid)?;
    }
    if parts.next().is_some() {
        return Err(Failure::Invalid);
    }
    Ok(n)
}
fn package(bytes: &[u8], current: &str) -> Result<Option<Package>> {
    let r: Release = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;
    if r.draft || r.prerelease || version(&r.tag_name)? <= version(current)? {
        return Ok(None);
    }
    let asset = r
        .assets
        .into_iter()
        .find(|a| a.name == SETUP && a.state == "uploaded")
        .ok_or(Failure::Invalid)?;
    let hash = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or(Failure::Invalid)?;
    let p = Package {
        tag: r.tag_name,
        hash: hash.to_ascii_lowercase(),
        size: asset.size,
    };
    if !(1..=LIMIT).contains(&p.size)
        || p.url() != asset.browser_download_url
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Failure::Invalid);
    }
    Ok(Some(p))
}
fn system() -> Result<PathBuf> {
    env::var_os("SystemRoot")
        .map(|v| PathBuf::from(v).join("System32"))
        .ok_or(Failure::Install)
}
fn curl() -> Result<Command> {
    let mut c = Command::new(system()?.join("curl.exe"));
    c.args([
        "-q",
        "--silent",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "7",
        "--user-agent",
        concat!("TarkovStats/", env!("CARGO_PKG_VERSION")),
    ])
    .env_remove(TOKEN_ENV)
    .stdin(Stdio::null())
    .stderr(Stdio::null())
    .creation_flags(0x08000000);
    Ok(c)
}
fn check() -> Result<Option<Package>> {
    let out = curl()?
        .args([
            "--max-time",
            "18",
            "--max-filesize",
            "1048576",
            "--header",
            "Accept: application/vnd.github+json",
            "--write-out",
            "%{http_code}",
            API,
        ])
        .output()
        .map_err(|_| Failure::Network)?;
    if !out.status.success() || out.stdout.len() < 3 {
        return Err(Failure::Network);
    }
    let (body, code) = out.stdout.split_at(out.stdout.len() - 3);
    match code {
        b"404" => Err(Failure::NoRelease),
        b"200" => package(body, env!("CARGO_PKG_VERSION")),
        _ => Err(Failure::Network),
    }
}
struct Download {
    path: PathBuf,
    hash: String,
    handed_off: bool,
}
impl Drop for Download {
    fn drop(&mut self) {
        if !self.handed_off {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn verified(data: &[u8], p: &Package) -> bool {
    data.len() as u64 == p.size
        && data.starts_with(b"MZ")
        && format!("{:x}", Sha256::digest(data)) == p.hash
}
fn download(p: Package) -> Result<Download> {
    let mut child = curl()?
        .args([
            "--fail",
            "--location",
            "--max-redirs",
            "4",
            "--max-time",
            "180",
            "--max-filesize",
            &p.size.to_string(),
            &p.url(),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| Failure::Network)?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(p.size + 1)
        .read_to_end(&mut data);
    if !child.wait().is_ok_and(|s| s.success()) || read.is_err() {
        return Err(Failure::Network);
    }
    if !verified(&data, &p) {
        return Err(Failure::Invalid);
    }
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(Failure::Install)?)
        .join("TarkovStatsApp")
        .join("Updates");
    fs::create_dir_all(&dir).map_err(|_| Failure::Install)?;
    let path = dir.join(format!(
        "Setup-{}-{}-{}.exe",
        p.tag,
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    let mut file = fs::File::create_new(&path).map_err(|_| Failure::Install)?;
    let d = Download {
        path,
        hash: p.hash,
        handed_off: false,
    };
    file.write_all(&data)
        .and_then(|_| file.sync_all())
        .map_err(|_| Failure::Install)?;
    Ok(d)
}
fn install(mut d: Download) -> Result<()> {
    let exe = env::current_exe().map_err(|_| Failure::Install)?;
    Command::new(system()?.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            include_str!("restart.ps1"),
        ])
        .env("TS_PARENT", std::process::id().to_string())
        .env("TS_EXE", exe)
        .env("TS_SETUP", &d.path)
        .env("TS_HASH", &d.hash)
        .env("TS_LANGUAGE", text("russian", "english"))
        .env_remove(TOKEN_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| Failure::Install)?;
    d.handed_off = true;
    Ok(())
}
enum Reply {
    Checked(Option<Package>),
    Downloaded(Download),
}
#[derive(Default)]
pub(super) struct Updates {
    job: Option<JoinHandle<Result<Reply>>>,
    available: Option<Package>,
    clicked: bool,
}
impl Updates {
    fn check(&mut self) {
        self.job = Some(std::thread::spawn(|| check().map(Reply::Checked)));
    }
    fn fetch(&mut self, p: Package) {
        self.job = Some(std::thread::spawn(move || {
            download(p).map(Reply::Downloaded)
        }));
    }
}
fn should_check_on_open(demo: bool, enabled: bool) -> bool {
    !demo && enabled
}

impl Journal {
    pub(super) fn check_on_open(&mut self) {
        if should_check_on_open(self.demo, self.auto_updates) {
            self.updates.check();
        }
        self.update_label();
    }
    pub(super) fn update_label(&self) {
        let state = &self.updates;
        let title = if state.job.is_some() {
            if state.clicked {
                text("Обновление…", "Updating…")
            } else {
                text("Проверка обновлений…", "Checking for updates…")
            }
            .to_owned()
        } else if let Some(p) = &state.available {
            format!(
                "{} {}",
                text("Установить и перезапустить", "Install and restart"),
                p.tag
            )
        } else {
            text("Проверить обновления", "Check for updates").to_owned()
        };
        set_caption(self.update_button, &title);
        let manual_title = if state.job.is_some() {
            if state.clicked {
                text("Обновление…", "Updating…").to_owned()
            } else {
                text("Проверка…", "Checking…").to_owned()
            }
        } else if let Some(p) = &state.available {
            format!("{} {}", text("Установить", "Install"), p.tag)
        } else {
            text("Проверить сейчас", "Check now").to_owned()
        };
        set_caption(self.manual_update_button, &manual_title);
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                self.manual_update_button,
                i32::from(state.job.is_none()),
            );
            InvalidateRect(self.manual_update_button, ptr::null(), 0);
            ShowWindow(
                self.update_button,
                if state.available.is_some() {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
            InvalidateRect(self.update_button, ptr::null(), 0);
        }
    }
    pub(super) fn request_update(&mut self, window: HWND) {
        if self.demo {
            show_message(
                window,
                text(
                    "В демонстрации обновления отключены.",
                    "Updates are disabled in demo mode.",
                ),
                MB_ICONINFORMATION,
            );
            return;
        }
        let s = &mut self.updates;
        if s.clicked {
            return;
        }
        if let Some(p) = s.available.clone() {
            s.clicked = true;
            s.fetch(p);
        } else {
            // A manual check alone never counts as consent to install.
            if s.job.is_none() {
                s.check();
            }
            self.manual_check = true;
        }
        self.update_label();
    }
    pub(super) fn poll_update(&mut self, window: HWND) {
        let s = &mut self.updates;
        if !s.job.as_ref().is_some_and(|j| j.is_finished()) {
            return;
        }
        let manual = std::mem::take(&mut self.manual_check) || s.clicked;
        s.clicked = false;
        let outcome = s
            .job
            .take()
            .unwrap()
            .join()
            .unwrap_or(Err(Failure::Network));
        let result = match outcome {
            Ok(Reply::Checked(p)) => {
                s.available = p;
                Ok(())
            }
            Ok(Reply::Downloaded(d)) => match install(d) {
                Ok(()) => {
                    unsafe {
                        DestroyWindow(window);
                    }
                    return;
                }
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        };
        self.update_label();
        if manual {
            let msg = match result {
                Err(Failure::NoRelease) => text(
                    "Публичный релиз пока недоступен. Приложение продолжит работать.",
                    "No public release is available yet. You can keep using the app.",
                ),
                Err(Failure::Invalid) => text(
                    "Установщик не прошёл проверку. Обновление отменено.",
                    "The installer failed verification. Update cancelled.",
                ),
                Err(Failure::Network) => text(
                    "Не удалось связаться с GitHub. Попробуйте позже.",
                    "Could not reach GitHub. Try again later.",
                ),
                Err(Failure::Install) => text(
                    "Не удалось запустить обновление.",
                    "Could not start the update.",
                ),
                Ok(()) if self.updates.available.is_some() => text(
                    "Есть обновление. Нажмите подсвеченную стрелку или «Установить» в настройках.",
                    "Update available. Click the highlighted arrow or Install in Settings.",
                ),
                Ok(()) => text(
                    "Установлена актуальная версия.",
                    "You have the latest version.",
                ),
            };
            show_message(
                window,
                msg,
                if result.is_err() {
                    MB_ICONWARNING
                } else {
                    MB_ICONINFORMATION
                },
            );
        }
    }
    pub(super) fn update_icon(&self, dc: &Canvas, r: RECT, focused: bool, hot: bool) {
        let bg = if hot { BORDER } else { PANEL };
        fill(dc, &r, bg);
        let c = if self.updates.available.is_some() {
            0x9de56b
        } else if self.updates.job.is_some() {
            MUTED
        } else {
            TEXT
        };
        render::download_icon(dc, c, bg, self.updates.clicked);
        if focused {
            frame(dc, &r, TEXT);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_checks_use_only_the_update_preference() {
        for (saved, expected) in [(None, true), (Some(true), true), (Some(false), false)] {
            let enabled = crate::windows::automatic_updates_value(saved);
            assert_eq!(enabled, expected);
            assert_eq!(should_check_on_open(false, enabled), expected);
            assert!(!should_check_on_open(true, enabled));
        }
    }

    #[test]
    fn stable_release_only() {
        let data = b"MZtest";
        let mut v = serde_json::json!({"tag_name":"v0.10.0","draft":false,"prerelease":false,"assets":[{"state":"uploaded","size":data.len(),"name":SETUP,"digest":format!("sha256:{:x}",Sha256::digest(data)),"browser_download_url":format!("{ROOT}/v0.10.0/{SETUP}")}]});
        let read = |v: &serde_json::Value| package(v.to_string().as_bytes(), "0.9.9");
        let p = read(&v).unwrap().unwrap();
        assert!(verified(data, &p));
        assert!(!verified(b"MZTEST", &p));
        assert!(
            package(v.to_string().as_bytes(), "0.10.0")
                .unwrap()
                .is_none()
        );
        assert!(
            package(v.to_string().as_bytes(), "1.0.0")
                .unwrap()
                .is_none()
        );
        v["prerelease"] = true.into();
        assert!(read(&v).unwrap().is_none());
        v["prerelease"] = false.into();
        v["assets"][0]["digest"] = serde_json::Value::Null;
        assert!(read(&v).is_err());
        v["assets"][0]["digest"] = format!("sha256:{}", "a".repeat(64)).into();
        v["assets"][0]["browser_download_url"] = "https://example.com/file.exe".into();
        assert!(read(&v).is_err());
        assert!(version("v1.2.3-beta").is_err());
        assert!(version("v1.2.3/../").is_err());
    }
}
