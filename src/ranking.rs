use crate::{Shared, text, windows};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
static BUSY: AtomicBool = AtomicBool::new(false);
fn load(data: &Shared, mode: &str, map: Option<&str>) -> Option<String> {
    let response = crate::sync::stats(data, mode, map)?;
    if response["version"].as_u64() != Some(2) {
        return None;
    }
    let mut body = String::new();
    if let Some(map) = map {
        body.push_str(&format!("{}: {}\n\n", text("Карта", "Map"), map));
    }
    if mode == "seasonal" {
        body.push_str(text("Активный сезон\n", "Active season\n"));
    }
    if response["community"].is_null() {
        body.push_str(text(
            "Пока недостаточно данных для сравнения.\n",
            "Not enough community data to compare yet.\n",
        ));
    }

    for (key, label) in [
        ("today", text("Сегодня (UTC)", "Today (UTC)")),
        ("yesterday", text("Вчера (UTC)", "Yesterday (UTC)")),
    ] {
        body.push_str(label);
        body.push_str(":\n");
        let day = response[key].as_array()?;
        if day.is_empty() {
            body.push_str(text("Недостаточно данных.\n", "Not enough data.\n"));
        }
        for (n, row) in day.iter().take(3).enumerate() {
            let map = row["map"]
                .as_str()?
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(32)
                .collect::<String>();
            body.push_str(&format!(
                "{}. {} — {}\n",
                n + 1,
                map,
                row["raids"].as_u64()?
            ));
        }
    }
    if let Some(position) = response["rank"]["position"].as_u64() {
        body.push_str(&format!(
            "\n{} #{} / {}\n",
            text("Ваше место", "Your rank"),
            position,
            response["rank"]["participants"].as_u64().unwrap_or(0)
        ));
    }
    for (key, label) in [
        ("own", text("Ваши рейды", "Your raids")),
        (
            "community",
            text("Рейды других установок", "Other installations"),
        ),
    ] {
        if let Some(n) = response[key]["raids"].as_u64() {
            body.push_str(&format!("{}: {}\n", label, n));
            let x = &response[key];
            if let (Some(s), Some(t)) = (x["survived"].as_u64(), x["known_outcome"].as_u64()) {
                if t > 0 {
                    body.push_str(&format!(
                        "{}: {:.1}% ({}/{})\n",
                        text("Выживание", "Survival"),
                        100.0 * s as f64 / t as f64,
                        s,
                        t
                    ));
                }
            }
            if let (Some(k), Some(t)) = (x["kills"].as_u64(), x["known_kills"].as_u64()) {
                if t > 0 {
                    body.push_str(&format!(
                        "{}: {:.2} ({})\n",
                        text("Убийств на рейд с данными", "Kills per raid with data"),
                        k as f64 / t as f64,
                        t
                    ));
                }
            }
        }
    }
    Some(body)
}
pub fn show(_window: HWND, index: usize, map: Option<String>, data: Shared) {
    if !windows::APP_SERVICES_ENABLED
        || !windows::sync_enabled()
        || index >= 4
        || BUSY.swap(true, Ordering::AcqRel)
    {
        return;
    }
    std::thread::spawn(move || {
        let mode = ["all", "regular", "seasonal", "pve"][index];
        let result = load(&data, mode, map.as_deref());
        if windows::sync_enabled() {
            let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
            let msg =
                wide(result.as_deref().unwrap_or_else(|| {
                    text("Статистика пока недоступна", "Statistics unavailable")
                }));
            let title = wide(text("Статистика сообщества", "Community statistics"));
            unsafe {
                MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), title.as_ptr(), MB_OK);
            }
        }
        BUSY.store(false, Ordering::Release);
    });
}
