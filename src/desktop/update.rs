//! Public stable releases only. No account data or credentials are sent.
#[path = "update_pins.rs"]
mod update_pins;
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Seek, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
};
use update_pins::Pins;
pub(super) const UPDATE: u16 = 180;
pub(super) const AUTO_UPDATE: u16 = 185;
pub(super) const CHECK_UPDATE: u16 = 186;
pub(super) const UPDATE_PROGRESS: u32 = WM_APP + 92;
pub(super) const UPDATE_FINISHED: u32 = WM_APP + 93;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UpdatePhase {
    Downloading { written: u64, total: u64 },
    Verifying,
    Restarting,
}

type Progress = Arc<Mutex<Option<UpdatePhase>>>;
fn set_progress(progress: &Progress, phase: Option<UpdatePhase>) {
    *progress.lock().unwrap_or_else(|e| e.into_inner()) = phase;
}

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
    Incomplete,
    Path,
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
    pins: Pins,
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
// Copy in bounded chunks; notify only after a successful write, never based on a timer.
fn copy_payload(
    mut source: impl Read,
    mut output: impl Write,
    p: &Package,
    mut notify: impl FnMut(UpdatePhase),
) -> Result<()> {
    let mut buf = [0; 32 * 1024];
    let mut prefix = [0; 2];
    let mut sha = Sha256::new();
    let mut written = 0u64;
    let mut last_percent = 0u64;
    loop {
        let n = match source.read(&mut buf) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result.map_err(|_| Failure::Network)?,
        };
        if n == 0 {
            break;
        }
        let next = written + n as u64;
        if next > p.size {
            return Err(Failure::Invalid);
        }
        output.write_all(&buf[..n]).map_err(|_| Failure::Install)?;
        if written < 2 {
            let at = written as usize;
            let len = (2 - at).min(n);
            prefix[at..at + len].copy_from_slice(&buf[..len]);
        }
        sha.update(&buf[..n]);
        written = next;
        let percent = written * 100 / p.size;
        if percent != last_percent {
            notify(UpdatePhase::Downloading {
                written,
                total: p.size,
            });
            last_percent = percent;
        }
    }
    if written != p.size {
        return Err(Failure::Incomplete);
    }
    notify(UpdatePhase::Verifying);
    if prefix != *b"MZ" || format!("{:x}", sha.finalize()) != p.hash {
        return Err(Failure::Invalid);
    }
    Ok(())
}
fn download(p: Package, notify: impl FnMut(UpdatePhase)) -> Result<Download> {
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(Failure::Install)?)
        .join("TarkovStatsApp")
        .join("Updates");
    let pins = Pins::directories(&dir, true)?;
    let path = dir.join(format!(
        "Setup-{}-{}-{}.exe",
        p.tag,
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    let partial = path.with_extension("part");
    // The OS owns this partial file's deletion, including abrupt termination.
    // No directory scan, name-based recovery or access to an older download.
    let mut file = partial_file(&partial)?;
    let transfer: Result<()> = (|| {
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
        let copied = match child.stdout.take() {
            Some(pipe) => copy_payload(pipe, &mut file, &p, notify),
            None => Err(Failure::Network),
        };
        if copied.is_err() {
            let _ = child.kill();
        }
        let status = child.wait();
        copied?;
        if !status.is_ok_and(|s| s.success()) {
            return Err(Failure::Network);
        }
        Ok(())
    })();
    transfer?;
    file.rewind().map_err(|_| Failure::Install)?;
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .map_err(|_| Failure::Install)?;
    let staged = Download {
        pins,
        path,
        hash: p.hash,
        handed_off: false,
    };
    let saved = std::io::copy(&mut file, &mut out).and_then(|n| {
        if n != p.size {
            return Err(std::io::Error::other("incomplete staging"));
        }
        out.sync_all()
    });
    drop(out);
    saved.map_err(|_| Failure::Install)?;
    Ok(staged)
}
fn partial_file(path: &std::path::Path) -> Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
        .open(path)
        .map_err(|_| Failure::Install)
}
fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}
enum HandoffMode {
    Standard,
    #[cfg(test)]
    Probe,
}
impl HandoffMode {
    fn command(self) -> &'static str {
        match self {
            Self::Standard => "Show-TarkovUpdateResult",
            #[cfg(test)]
            Self::Probe => {
                concat!(
                    "$PSModuleAutoLoadingPreference = 'None'; ",
                    "Remove-Module Microsoft.PowerShell.Utility -Force -ErrorAction SilentlyContinue; ",
                    "if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) { exit 94 }; ",
                    "$code = Invoke-TarkovRestart; ",
                    "[IO.File]::WriteAllText($env:TS_TEST_CODE, [string]$code)"
                )
            }
        }
    }
}
fn handoff_command(
    d: &Download,
    exe: &std::path::Path,
    parent: u32,
    mode: HandoffMode,
) -> Result<Command> {
    let mut command = Command::new(system()?.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &format!("{}\n{}", include_str!("restart.ps1"), mode.command()),
        ])
        .env("TS_PARENT", parent.to_string())
        .env("TS_EXE", exe)
        .env("TS_SETUP", &d.path)
        .env("TS_HASH", &d.hash)
        .env("TS_LANGUAGE", text("russian", "english"))
        .env_remove(TOKEN_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000);
    Ok(command)
}
fn start_handoff(
    d: &Download,
    command: &mut Command,
    app: &std::path::Path,
) -> Result<std::process::Child> {
    let mut child = command.spawn().map_err(|_| Failure::Install)?;
    if let Err(e) = d.pins.pass(&mut child, &d.path, app) {
        // Only our own helper, still blocked on stdin; the installer has not started.
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(child)
}
fn install(mut d: Download) -> Result<()> {
    let exe = env::current_exe().map_err(|_| Failure::Install)?;
    let mut helper = handoff_command(&d, &exe, std::process::id(), HandoffMode::Standard)?;
    start_handoff(&d, &mut helper, &exe)?;
    d.handed_off = true;
    Ok(())
}
enum Reply {
    Checked(Option<Package>),
    Downloaded(Download),
}
#[derive(Default)]
pub(super) struct Updates {
    job: Option<mpsc::Receiver<Result<Reply>>>,
    available: Option<Package>,
    clicked: bool,
    progress: Progress,
}
impl Updates {
    fn start_job(
        &mut self,
        notify: Option<usize>,
        work: impl FnOnce() -> Result<Reply> + Send + 'static,
    ) {
        let (send, receive) = mpsc::channel();
        self.job = Some(receive);
        std::thread::spawn(move || {
            // Publish first: a GUI wake may be processed before this thread exits.
            if send.send(work()).is_ok()
                && let Some(hwnd) = notify
            {
                unsafe {
                    PostMessageW(hwnd as HWND, UPDATE_FINISHED, 0, 0);
                }
            }
        });
    }
    fn check(&mut self) {
        self.start_job(None, || check().map(Reply::Checked));
    }
    pub(super) fn progress(&self) -> Option<UpdatePhase> {
        *self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn fetch(&mut self, p: Package, window: HWND) {
        set_progress(
            &self.progress,
            Some(UpdatePhase::Downloading {
                written: 0,
                total: p.size,
            }),
        );
        let progress = Arc::clone(&self.progress);
        let hwnd = window as usize;
        self.start_job(Some(hwnd), move || {
            download(p, |phase| {
                set_progress(&progress, Some(phase));
                // No pointer travels through the queue; an obsolete notify can only repaint.
                unsafe {
                    PostMessageW(hwnd as HWND, UPDATE_PROGRESS, 0, 0);
                }
            })
            .map(Reply::Downloaded)
        });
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
            self.update_overlay = super::update_overlay::Overlay::open(window, &p.tag);
            if self.update_overlay.is_none() {
                show_message(
                    window,
                    text(
                        "Не удалось открыть окно обновления. Обновление не начато.",
                        "Could not open the update window. The update has not started.",
                    ),
                    MB_ICONWARNING,
                );
                return;
            }
            s.clicked = true;
            s.fetch(p, window);
            self.refresh_update_overlay(window);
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
        let Some(receiver) = &s.job else { return };
        let outcome = match receiver.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Disconnected) => Err(Failure::Install),
            Err(mpsc::TryRecvError::Empty) => return,
        };
        s.job = None;
        let manual = std::mem::take(&mut self.manual_check) || s.clicked;
        s.clicked = false;
        let result = match outcome {
            Ok(Reply::Checked(p)) => {
                s.available = p;
                Ok(())
            }
            Ok(Reply::Downloaded(d)) => {
                set_progress(&self.updates.progress, Some(UpdatePhase::Restarting));
                self.refresh_update_overlay(window);
                match install(d) {
                    Ok(()) => {
                        unsafe {
                            DestroyWindow(window);
                        }
                        return;
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        };
        set_progress(&self.updates.progress, None);
        self.refresh_update_overlay(window);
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
                Err(Failure::Incomplete) => text(
                    "Загрузка прервалась. Обновление не установлено. Попробуйте ещё раз.",
                    "The download was incomplete. No update was installed. Please try again.",
                ),
                Err(Failure::Network) => text(
                    "Не удалось связаться с GitHub. Попробуйте позже.",
                    "Could not reach GitHub. Try again later.",
                ),
                Err(Failure::Path) => text(
                    "Не удалось безопасно открыть локальную папку обновления. Скачайте установщик вручную из GitHub Releases.",
                    "The update path is not a supported local folder. Install manually from GitHub Releases.",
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
        assert!(copy_payload(&data[..], Vec::new(), &p, |_| {}).is_ok());
        assert_eq!(
            copy_payload(&b"MZTEST"[..], Vec::new(), &p, |_| {}),
            Err(Failure::Invalid)
        );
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
        for size in [serde_json::Value::Null, 0.into(), (LIMIT + 1).into()] {
            v["assets"][0]["size"] = size;
            assert!(read(&v).is_err());
        }
        v["assets"][0]["size"] = data.len().into();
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

#[cfg(test)]
#[path = "update_tests.rs"]
mod update_tests;
