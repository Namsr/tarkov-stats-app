//! Manual, local support report. Never forward raw log lines or serialized raid rows.
use super::*;
use chrono::Utc;
use std::fmt::Write as _;

#[derive(Default)]
struct Attempt {
    pages: [u32; 6],
    facts: BTreeMap<&'static str, String>,
    finished: bool,
    linked: bool,
}
fn token<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace()
        .find_map(|s| s.strip_prefix(key))
        .map(|s| s.trim_matches(|c| matches!(c, ',' | '"' | '}')))
}
fn size_pair(s: &str) -> Option<String> {
    let (a, b) = s.split_once('x')?;
    let (a, b) = (a.parse::<u16>().ok()?, b.parse::<u16>().ok()?);
    Some(format!("{a}x{b}"))
}
const PAGES: [&str; 6] = ["outcome", "kills", "stats", "end", "menu", "unclassified"];
impl Attempt {
    fn add(&mut self, line: &str) {
        if let Some(i) = PAGES.iter().position(|k| token(line, "page=") == Some(*k)) {
            self.pages[i] += 1;
        }
        if line.starts_with("finish ") {
            self.finished = true;
        }
        if let Some(size) = token(line, "size=").and_then(size_pair) {
            self.facts.insert("frame", size);
        }
        if let Some(size) = token(line, "client=").and_then(size_pair) {
            self.facts.insert("client", size);
        }
        for (key, choices) in [
            (
                "window",
                &[
                    "covers_monitor",
                    "framed",
                    "borderless",
                    "minimized",
                    "unknown",
                    "missing",
                ][..],
            ),
            (
                "db",
                &[
                    "no_result",
                    "scan_failed",
                    "no_unique_raid",
                    "disabled",
                    "lock_failed",
                    "raid_save_failed",
                    "saved",
                    "already_saved",
                    "outcome_save_failed",
                ][..],
            ),
            ("wgc", &["open", "error", "init_error"][..]),
            ("combat_saved", &["true", "false"][..]),
            ("focus", &["true", "false"][..]),
            ("background", &["true", "false"][..]),
            ("ocr", &["true", "false"][..]),
            ("combat", &["true", "false"][..]),
        ] {
            if let Some(v) = token(line, &format!("{key}="))
                && choices.contains(&v)
            {
                self.facts.insert(key, v.into());
            }
        }
        if let Some(v) = line
            .split_once("stop: \"")
            .and_then(|(_, v)| v.split('"').next())
            && [
                "sampling",
                "last_page",
                "timeout",
                "recognized",
                "ocr_unavailable",
                "wgc_error",
                "paused",
                "disabled",
                "focus_lost",
                "session_changed",
                "worker_failed",
                "badge_limit",
            ]
            .contains(&v)
        {
            self.facts.insert("stop", v.into());
        }
        for key in [
            "lag_ms",
            "pages",
            "rows",
            "page_queue_drops",
            "monitors",
            "dpi",
            "unknown",
        ] {
            if let Some(n) = token(line, &format!("{key}=")).and_then(|v| v.parse::<u32>().ok()) {
                self.facts.insert(key, n.to_string());
            }
        }
        for key in [
            "samples",
            "wgc_frames",
            "wgc_empty",
            "wgc_errors",
            "blank",
            "readers",
            "reads",
            "errors",
            "badges",
            "timers",
            "dropped",
        ] {
            if let Some(n) = line
                .split_once(&format!("{key}: "))
                .and_then(|(_, s)| s.split(',').next()?.parse::<u32>().ok())
            {
                self.facts.insert(key, n.to_string());
            }
        }
        if line.starts_with("wgc=error")
            && let Some(s) = token(line, "code=")
        {
            let h = s
                .trim_start_matches("HRESULT(")
                .trim_end_matches(')')
                .trim_start_matches("0x");
            if h.len() == 8 && h.bytes().all(|c| c.is_ascii_hexdigit()) {
                self.facts.insert("HRESULT", format!("0x{h}"));
            }
        }
    }
    fn summary(&self) -> String {
        let mut out = String::new();
        let fact = |key: &str| self.facts.get(key).map(String::as_str);
        let reason = if fact("window") == Some("minimized") && fact("wgc_frames") == Some("0") {
            "minimized"
        } else if fact("stop") == Some("paused") || fact("stop") == Some("focus_lost") {
            "lost_focus"
        } else if fact("stop") == Some("wgc_error") {
            "capture_error"
        } else if fact("wgc_frames") == Some("0") {
            "no_frames"
        } else if fact("stop") == Some("ocr_unavailable") {
            "ocr_unavailable"
        } else if fact("db") == Some("no_unique_raid") {
            "raid_match_failed"
        } else if fact("db") == Some("no_result") {
            "outcome_missing"
        } else {
            ""
        };
        if !reason.is_empty() {
            let _ = write!(out, "check={reason} ");
        }
        for (k, v) in &self.facts {
            let _ = write!(out, "{k}={v} ");
        }
        if !self.finished {
            out.push_str("incomplete ");
        }
        if self.pages.iter().any(|n| *n > 0) {
            let _ = write!(
                out,
                "seen={}",
                PAGES
                    .iter()
                    .zip(self.pages)
                    .filter(|(_, n)| *n > 0)
                    .map(|(k, _)| *k)
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        out
    }
}
#[derive(Default)]
struct Events {
    attempts: BTreeMap<i64, Attempt>,
    active: Option<i64>,
    last: &'static str,
    stale: u32,
    supported: Option<bool>,
}
fn stamp(s: &str) -> Option<i64> {
    Some(DateTime::parse_from_rfc3339(s).ok()?.timestamp_millis())
}
impl Events {
    fn parse(&mut self, raw: &str, now: i64) {
        for line in raw.lines() {
            let Some((date, msg)) = line.split_once(' ') else {
                continue;
            };
            if !stamp(date).is_some_and(|t| (now - 72 * 3600000..=now).contains(&t)) {
                continue;
            }
            if let Some(s) = msg.strip_prefix("state=") {
                if let Some(v) = [
                    "watching",
                    "started",
                    "disabled",
                    "waiting_for_game_focus",
                    "no_log_directory",
                    "waiting_for_logs",
                ]
                .into_iter()
                .find(|k| *k == s)
                {
                    self.last = v;
                }
                self.active = None;
                continue;
            }
            if msg.starts_with("backend=wgc ") {
                self.supported = token(msg, "supported=").and_then(|s| s.parse().ok());
            }
            if msg.starts_with("wgc=init_error") {
                self.last = "capture_init_error";
            }
            if msg.starts_with("stale ") {
                self.stale += 1;
            }
            if msg.starts_with("trigger ") || msg.starts_with("finish ") {
                self.active = msg
                    .split_once("end=")
                    .and_then(|(_, s)| s.split_once(" UTC"))
                    .and_then(|(d, _)| {
                        chrono::NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M:%S%.f").ok()
                    })
                    .map(|d| d.and_utc().timestamp_millis());
            }
            if let Some(id) = self.active {
                self.attempts.entry(id).or_default().add(msg);
                if msg.starts_with("finish ") {
                    self.active = None;
                }
            }
        }
    }
}
fn report(raids: &[RaidRow], mut events: Events, now: i64, state: &str) -> String {
    use crate::windows as w;
    let mut out = format!(
        "Tarkov Stats {} | Windows | 72h | v1\n",
        env!("CARGO_PKG_VERSION")
    );
    let state = match state {
        "ready" => "ready",
        "path" => "no_logs_path",
        "error" => "scan_error",
        "cleanup" => "cleanup",
        _ => "unknown",
    };
    let _ = writeln!(
        out,
        "journal={state} watcher={} WGC={} stale={} attempts={}",
        if events.last.is_empty() {
            "unknown"
        } else {
            events.last
        },
        events
            .supported
            .map_or("unknown", |b| if b { "yes" } else { "no" }),
        events.stale,
        events.attempts.len()
    );
    let _ = writeln!(
        out,
        "now: watch={} outcome_ocr={} combat_ocr={} details={} background={} local_png={} monitors={}",
        w::watch_preference().unwrap_or(false),
        w::ocr_enabled(),
        w::combat_enabled(),
        w::combat_details_enabled(),
        w::background_enabled(),
        w::save_raid_screens(),
        unsafe { GetSystemMetrics(SM_CMONITORS) }
    );
    let mut count = 0;
    for r in raids.iter().filter(|r| r.arena.is_none()) {
        let end = r.ended_at.as_deref().and_then(stamp);
        let estimated = r.estimated_end.as_deref().and_then(stamp);
        let Some(t) = end.or(estimated).or_else(|| stamp(&r.started_at)) else {
            continue;
        };
        if !(now - 72 * 3600000..=now).contains(&t) {
            continue;
        }
        count += 1;
        let map = MAPS
            .iter()
            .find(|m| m.0 == r.map)
            .map(|m| m.0)
            .unwrap_or("other");
        let role = match r.role.as_deref() {
            Some("pmc") => "pmc",
            Some("scav") => "scav",
            _ => "?",
        };
        let _ = write!(
            out,
            "\n#{count} {}-{}h {map} {role} end={} outcome={} timer={}",
            (now - t) / 86400000 * 24,
            (now - t) / 86400000 * 24 + 24,
            end.is_some() || estimated.is_some(),
            r.outcome.is_some(),
            r.screen_seconds.is_some()
        );
        if let Some(s) = &r.combat {
            let missing = [
                ("xp", s.xp.is_none()),
                ("level", s.pmc_level.is_none() && role != "scav"),
                ("bar", s.progress.is_none() && role != "scav"),
                ("xp_parts", s.xp_parts.is_empty()),
                ("hits", s.hits.is_none()),
                ("shots", s.shots.is_none()),
                ("damage", s.damage.is_none()),
                ("armor", s.armor_damage.is_none()),
                ("accuracy", s.accuracy_bp.is_none()),
                ("fatal", s.fatal_hits.is_none()),
                (
                    "headshots",
                    s.headshots.is_none() && s.head_kills().is_none(),
                ),
            ];
            let _ = write!(
                out,
                " kills={} rows={} unknown_factions={} names_read={} missing=[{}]",
                s.kills.map(|v| v.to_string()).unwrap_or("?".into()),
                s.victims.len(),
                s.victims.iter().filter(|f| *f == "UNKNOWN").count(),
                s.details.iter().filter(|d| d.name.is_some()).count(),
                missing
                    .iter()
                    .filter(|v| v.1)
                    .map(|v| v.0)
                    .collect::<Vec<_>>()
                    .join(",")
            );
        } else {
            out.push_str(" combat=absent");
        }
        let matched = [end, estimated]
            .into_iter()
            .flatten()
            .find(|id| events.attempts.contains_key(id));
        if let Some(id) = matched
            && let Some(event) = events.attempts.get_mut(&id)
        {
            event.linked = true;
            let _ = write!(out, "\n  {}", event.summary());
            if r.combat
                .as_ref()
                .is_some_and(|s| s.hits.is_none() || s.shots.is_none())
                && event.pages[2] > 0
            {
                out.push_str(" check=stats_seen_values_missing");
            }
        } else {
            out.push_str("\n  capture_log=unmatched");
        }
    }
    for a in events.attempts.values().filter(|a| !a.linked) {
        let _ = write!(out, "\nUnmatched capture: {}", a.summary());
    }
    let _ = writeln!(out, "\nRaids={count}");
    out.replace('\n', "\r\n")
}
fn build(ui: &Journal) -> String {
    let now = Utc::now().timestamp_millis();
    let mut events = Events::default();
    if !ui.demo
        && let Some(base) = std::env::var_os("LOCALAPPDATA")
    {
        let base = std::path::PathBuf::from(base).join("TarkovStatsApp");
        for name in ["autoscreen.previous.log", "autoscreen.log"] {
            if let Ok(raw) = std::fs::read_to_string(base.join(name)) {
                events.parse(&raw, now);
            }
        }
    }
    let state = ui.data.try_lock().map(|a| a.state).unwrap_or("unknown");
    report(&ui.raids, events, now, state)
}

const EDIT_ID: u16 = 992;
const COPY_ID: u16 = 993;
unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                let inst = GetModuleHandleW(ptr::null());
                set_caption(
                    hwnd,
                    text("Диагностика за 72 часа", "Diagnostics · last 72 hours"),
                );
                let body = &*(lp as *const String);
                let edit = child(
                    hwnd,
                    inst,
                    w!("EDIT"),
                    "",
                    EDIT_ID,
                    (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_BORDER,
                );
                SendMessageW(edit, EM_SETLIMITTEXT, body.len().max(65536), 0);
                set_caption(edit, body);
                let copy = child(
                    hwnd,
                    inst,
                    w!("BUTTON"),
                    text("Скопировать отчёт", "Copy report"),
                    COPY_ID,
                    BS_DEFPUSHBUTTON as u32,
                );
                let close = child(
                    hwnd,
                    inst,
                    w!("BUTTON"),
                    text("Закрыть", "Close"),
                    IDCANCEL as u16,
                    0,
                );
                let notice = child(
                    hwnd,
                    inst,
                    w!("STATIC"),
                    text(
                        "Проверьте текст перед отправкой. Ники, пути, ключи и снимки не включены. Отчёт никуда не отправляется автоматически.",
                        "Review before sharing. Names, paths, keys and screenshots are excluded. Nothing is sent automatically.",
                    ),
                    994,
                    0,
                );
                SetWindowLongW(
                    notice,
                    GWL_STYLE,
                    GetWindowLongW(notice, GWL_STYLE) & !(WS_TABSTOP as i32),
                );
                let f = SendMessageW(
                    GetDlgItem(GetParent(hwnd), SUPPORT as i32),
                    WM_GETFONT,
                    0,
                    0,
                );
                for h in [edit, copy, close, notice] {
                    SendMessageW(h, WM_SETFONT, f as usize, 1);
                }
                let (w, h) = size(hwnd);
                place(notice, 14, 10, w - 28, 58);
                place(edit, 14, 70, w - 28, h - 128);
                place(copy, 14, h - 46, 186, 34);
                place(close, w - 126, h - 46, 112, 34);
                SendMessageW(edit, EM_SETSEL, 0, 0);
                native_focus(copy);
                0
            }
            WM_COMMAND if wp as u16 == COPY_ID || wp as u16 == IDOK as u16 => {
                use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
                let edit = GetDlgItem(hwnd, EDIT_ID as i32);
                let before = GetClipboardSequenceNumber();
                SendMessageW(edit, EM_SETSEL, 0, -1);
                SendMessageW(edit, WM_COPY, 0, 0);
                SendMessageW(edit, EM_SETSEL, 0, 0);
                set_caption(
                    GetDlgItem(hwnd, COPY_ID as i32),
                    if GetClipboardSequenceNumber() != before {
                        text("Скопировано", "Copied")
                    } else {
                        text("Повторить копирование", "Retry copy")
                    },
                );
                1
            }
            WM_COMMAND if wp as u16 == IDCANCEL as u16 => {
                EndDialog(hwnd, 0);
                1
            }
            WM_CLOSE => {
                EndDialog(hwnd, 0);
                1
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                SetTextColor(dc, TEXT);
                SetBkColor(dc, INPUT);
                SetDCBrushColor(dc, INPUT);
                GetStockObject(DC_BRUSH) as isize
            }
            _ => 0,
        }
    }
}
pub(super) fn show(ui: &Journal, window: HWND) {
    let body = build(ui);
    // DWORD-aligned DLGTEMPLATE with no resources or variable strings. Controls created above.
    let mut template = [0u32; 6];
    template[0] = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32 | DS_CENTER as u32;
    template[3] = 340 << 16;
    template[4] = 230;
    unsafe {
        if DialogBoxIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.as_ptr().cast(),
            window,
            Some(dialog),
            &body as *const _ as isize,
        ) == -1
        {
            show_message(
                window,
                text("Не удалось открыть отчёт.", "Could not open report."),
                MB_ICONERROR,
            );
        }
    }
}

#[test]
fn report_filters_by_time_and_never_echoes_arbitrary_strings() {
    let now = stamp("2026-12-29T21:00:00Z").unwrap();
    let mut events = Events::default();
    events.parse("2026-12-26T20:59:59Z state=disabled\n2026-12-26T21:00:00Z state=watching\n2026-12-29T20:00:00Z trigger end=2026-12-29 20:00:00 UTC lag_ms=4\n2026-12-29T20:00:01Z page=stats nickname=SECRET\n2026-12-29T20:00:02Z first_frame size=2560x1440 token=SECRET\n2026-12-29T20:00:03Z finish end=2026-12-29 20:00:00 UTC db=SECRET stop: \"SECRET\" rows=SECRET\n2026-12-29T22:00:00Z state=disabled",now);
    let s = report(&[], events, now, "SECRET");
    assert!(
        s.contains("watcher=watching") && s.contains("seen=stats") && s.contains("frame=2560x1440")
    );
    assert!(!s.contains("SECRET") && !s.contains("2026-"));
}

#[test]
#[ignore = "uses the local journal in read-only mode"]
fn support_local_preview() {
    let root =
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("TarkovStatsApp");
    let db = rusqlite::Connection::open_with_flags(
        root.join("journal.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let raids = crate::rows(&db, false).unwrap();
    let mut events = Events::default();
    let now = stamp("2026-12-29T20:00:00Z").unwrap();
    for name in ["autoscreen.previous.log", "autoscreen.log"] {
        if let Ok(raw) = std::fs::read_to_string(root.join(name)) {
            events.parse(&raw, now);
        }
    }
    let body = report(&raids, events, now, "ready");
    assert!(
        body.contains("lighthouse pmc")
            && body.contains("frame=1920x1080")
            && body.contains("check=stats_seen_values_missing")
    );
    for raid in &raids {
        assert!(!body.contains(&raid.id) && !body.contains(&raid.started_at));
        if let Some(s) = &raid.combat {
            for d in &s.details {
                if let Some(n) = &d.name
                    && n.len() > 6
                {
                    assert!(!body.contains(n));
                }
            }
        }
    }
    println!(
        "preview bytes={} linked={} raids={}",
        body.len(),
        body.matches("frame=").count(),
        body.matches("\n#").count()
    );
}
