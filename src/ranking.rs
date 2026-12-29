use crate::{TOKEN_ENV, text, windows};
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
static BUSY: AtomicBool = AtomicBool::new(false);
fn load(mode: &str) -> Option<String> {
    if !windows::sync_enabled() {
        return None;
    }
    let mut url = format!("https://tarkovstats.ru/api/leaderboard?mode={mode}&limit=10");
    if let Some(id) = std::env::var("TARKOV_STATS_AID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|id| *id > 0)
    {
        url.push_str(&format!("&aid={id}"))
    }
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe");
    let output = std::process::Command::new(exe)
        .env_remove(TOKEN_ENV)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-filesize",
            "262144",
            "--max-time",
            "8",
            &url,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    if response["meta"]["mode"].as_str() != Some(mode) {
        return None;
    }
    let mut body = String::new();
    if let Some(rank) = response["subject"]["position"].as_u64() {
        body.push_str(&format!("{} #{rank}\n\n", text("Ваше место", "Your rank")))
    }
    for row in response["top"].as_array()?.iter().take(10) {
        let Some(n) = row["position"].as_u64() else {
            continue;
        };
        let name: String = row["nickname"]
            .as_str()?
            .chars()
            .filter(|c| !c.is_control())
            .take(30)
            .collect();
        body.push_str(&format!("#{n}     {name}\n"));
    }
    (!body.is_empty()).then_some(body)
}
pub fn show(_window: HWND, index: usize) {
    if !windows::sync_enabled() || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        let mode = ["regular", "regular", "pvp-season", "pve", "arena"][index];
        let result = load(mode);
        if windows::sync_enabled() {
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
            let msg =
                wide(result.as_deref().unwrap_or_else(|| {
                    text("Рейтинг временно недоступен", "Leaderboard unavailable")
                }));
            let title = wide(&format!(
                "{} · {}",
                text("Общий рейтинг", "Overall leaderboard"),
                ["PvP", "PvP", "PvP Season", "PvE", "Arena · Blast Gang"][index]
            ));
            unsafe {
                MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_OK);
            }
        }
        BUSY.store(false, Ordering::Release);
    });
}
