use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, SHGetKnownFolderPath, ShellLink,
};

use crate::core::calendar::gregorian_to_jdn;
use crate::core::config::{log_line, OffDeskConfig};
use crate::platform::renderer::VAZIRMATN_BOLD_TTF;

const REPORT_TEMPLATE: &str = include_str!("../../assets/report_template.html");
const FONT_MARKER: &str = "/*__OFFDESK_FONT_B64__*/";
const META_START: &str = "/*__OFFDESK_META__*/";
const META_END: &str = "/*__END_OFFDESK_META__*/";
const SESSIONS_START: &str = "/*__OFFDESK_SESSIONS__*/";
const SESSIONS_END: &str = "/*__END_OFFDESK_SESSIONS__*/";
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
const JDN_1970: i64 = 2_440_588;

/// A single recorded away session using local wall-clock seconds since 1970-01-01 00:00:00.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRecord {
    pub start_epoch: i64,
    pub end_epoch: i64,
    pub idle_offset_secs: u64,
}

/// Active session logger writing heartbeats to `sessions.log` and generating `report.html` on exit.
pub struct SessionLogger {
    report_dir: PathBuf,
    log_path: PathBuf,
    session_id: String,
    start_epoch: i64,
    last_heartbeat: Instant,
}

impl SessionLogger {
    /// Starts a new session log entry in `report_dir` (returns `None` on I/O error without crashing).
    pub fn start(report_dir: PathBuf, idle_offset_secs: u64) -> Option<Self> {
        if let Err(err) = fs::create_dir_all(&report_dir) {
            log_line(&format!(
                "History disabled (cannot create report dir {:?}): {err}",
                report_dir
            ));
            return None;
        }

        let start_epoch = local_epoch_secs();
        let pid = std::process::id();
        let session_id = format!("{start_epoch}-{pid}");
        let log_path = report_dir.join("sessions.log");

        if let Err(err) = append_log_line(
            &log_path,
            &format!("S {session_id} {start_epoch} {idle_offset_secs}"),
        ) {
            log_line(&format!("History start write failed: {err}"));
            return None;
        }

        Some(Self {
            report_dir,
            log_path,
            session_id,
            start_epoch,
            last_heartbeat: Instant::now(),
        })
    }

    /// Writes a crash/power-loss-safe heartbeat at most once per minute.
    pub fn heartbeat(&mut self) {
        if self.last_heartbeat.elapsed() < HEARTBEAT_INTERVAL {
            return;
        }
        self.last_heartbeat = Instant::now();
        let now = local_epoch_secs().max(self.start_epoch);
        if let Err(err) = append_log_line(&self.log_path, &format!("H {} {now}", self.session_id)) {
            log_line(&format!("History heartbeat write failed: {err}"));
        }
    }

    /// Marks the session ended, compacts `sessions.log`, and atomically regenerates `report.html`.
    pub fn finish(self) {
        let end_epoch = local_epoch_secs().max(self.start_epoch);
        if let Err(err) =
            append_log_line(&self.log_path, &format!("E {} {end_epoch}", self.session_id))
        {
            log_line(&format!("History end write failed: {err}"));
        }

        if let Err(err) = compact_and_regenerate(&self.report_dir) {
            log_line(&format!("History report generation failed: {err}"));
        }
    }
}

/// Compacts `sessions.log` inside `report_dir` and atomically writes `report.html` using saved settings.
pub fn compact_and_regenerate(report_dir: &Path) -> std::io::Result<PathBuf> {
    let cfg = OffDeskConfig::load_default();
    compact_and_regenerate_with_options(report_dir, cfg.persian_report, cfg.desktop_report_shortcut)
}

/// Compacts `sessions.log` inside `report_dir`, writes `report.html`, and optionally syncs Desktop shortcut.
pub fn compact_and_regenerate_with_options(
    report_dir: &Path,
    persian_report: bool,
    sync_desktop_shortcut: bool,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(report_dir)?;
    let log_path = report_dir.join("sessions.log");
    let raw = fs::read_to_string(&log_path).unwrap_or_default();
    let sessions = parse_sessions_log(&raw);

    if !raw.is_empty() {
        let compacted = serialize_compacted_log(&sessions);
        atomic_write(&log_path, compacted.as_bytes())?;
    }

    let user = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".to_string());
    let generated = format_local_now(persian_report);
    let html = render_report_html(&sessions, &user, &host, &generated, persian_report);

    let report_path = report_dir.join("report.html");
    atomic_write(&report_path, html.as_bytes())?;

    if sync_desktop_shortcut {
        if let Err(err) = ensure_desktop_report_shortcut(&report_path) {
            log_line(&format!("Desktop shortcut sync failed: {err}"));
        }
    }

    Ok(report_path)
}

fn desktop_dir() -> Option<PathBuf> {
    let known = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, Default::default(), None) }
        .ok()
        .and_then(|pwstr| {
            let path = unsafe { pwstr.to_string().ok() }.map(PathBuf::from);
            unsafe {
                CoTaskMemFree(Some(pwstr.0.cast()));
            }
            path
        });

    known.or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|p| p.join("Desktop"))
    })
}

/// Returns the Desktop path for the OffDesk report shortcut (`Desktop\OffDesk Report.lnk`).
pub fn desktop_shortcut_path() -> Option<PathBuf> {
    desktop_dir().map(|d| d.join("OffDesk Report.lnk"))
}

/// Creates or updates `OffDesk Report.lnk` on the user's Desktop pointing to `report_path`.
pub fn ensure_desktop_report_shortcut(report_path: &Path) -> Result<PathBuf, String> {
    let shortcut_path =
        desktop_shortcut_path().ok_or_else(|| "Desktop folder path is unavailable".to_string())?;
    if let Some(parent) = shortcut_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let should_uninit = hr.is_ok();

    let res: windows::core::Result<()> = (|| {
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
        unsafe {
            link.SetPath(&HSTRING::from(report_path.as_os_str()))?;
            if let Some(parent) = report_path.parent() {
                let _ = link.SetWorkingDirectory(&HSTRING::from(parent.as_os_str()));
            }
            let _ = link.SetDescription(w!("Open OffDesk Away-Time Activity Report"));
            if let Ok(exe) = std::env::current_exe() {
                let _ = link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0);
            }
            let persist: IPersistFile = link.cast()?;
            persist.Save(&HSTRING::from(shortcut_path.as_os_str()), true)?;
        }
        Ok(())
    })();

    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }

    res.map(|()| shortcut_path).map_err(|e| e.to_string())
}

/// Removes `OffDesk Report.lnk` from the user's Desktop if present.
pub fn remove_desktop_report_shortcut() {
    if let Some(path) = desktop_shortcut_path() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Parses raw `sessions.log` lines (`C`, `S`, `H`, `E`) into merged, sorted `SessionRecord`s.
pub fn parse_sessions_log(content: &str) -> Vec<SessionRecord> {
    let mut completed: Vec<SessionRecord> = Vec::new();
    let mut active: BTreeMap<String, (i64, i64, u64)> = BTreeMap::new();

    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["C", start_s, end_s, off_s] => {
                if let (Ok(start), Ok(end), Ok(off)) = (
                    start_s.parse::<i64>(),
                    end_s.parse::<i64>(),
                    off_s.parse::<u64>(),
                ) {
                    if end >= start {
                        completed.push(SessionRecord {
                            start_epoch: start,
                            end_epoch: end,
                            idle_offset_secs: off,
                        });
                    }
                }
            }
            ["S", id, start_s, off_s] => {
                if let (Ok(start), Ok(off)) = (start_s.parse::<i64>(), off_s.parse::<u64>()) {
                    active.insert((*id).to_string(), (start, start, off));
                }
            }
            ["H", id, now_s] | ["E", id, now_s] => {
                if let Ok(now) = now_s.parse::<i64>() {
                    if let Some(entry) = active.get_mut(*id) {
                        if now > entry.1 {
                            entry.1 = now;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for (_id, (start, end, off)) in active {
        if end > start || off > 0 {
            completed.push(SessionRecord {
                start_epoch: start,
                end_epoch: end.max(start),
                idle_offset_secs: off,
            });
        }
    }

    completed.sort_by_key(|r| (r.start_epoch, r.end_epoch));
    completed
}

/// Serializes merged sessions into compact `C <start> <end> <idle_offset>` format.
pub fn serialize_compacted_log(sessions: &[SessionRecord]) -> String {
    let mut out = String::with_capacity(sessions.len() * 32);
    for s in sessions {
        out.push_str(&format!(
            "C {} {} {}\n",
            s.start_epoch, s.end_epoch, s.idle_offset_secs
        ));
    }
    out
}

/// Renders the standalone HTML activity report (American English by default, optional Persian/Jalali).
pub fn render_report_html(
    sessions: &[SessionRecord],
    user: &str,
    host: &str,
    generated: &str,
    persian_report: bool,
) -> String {
    let font_b64 = base64_encode(VAZIRMATN_BOLD_TTF);

    let meta_json = format!(
        "{{\"user\":\"{}\",\"host\":\"{}\",\"generated\":\"{}\",\"persian\":{},\"sample\":false}}",
        escape_json(user),
        escape_json(host),
        escape_json(generated),
        persian_report,
    );

    let mut sessions_json = String::with_capacity(sessions.len() * 44 + 2);
    sessions_json.push('[');
    for (idx, s) in sessions.iter().enumerate() {
        if idx > 0 {
            sessions_json.push(',');
        }
        sessions_json.push_str(&format!(
            "{{\"s\":{},\"e\":{},\"o\":{}}}",
            s.start_epoch, s.end_epoch, s.idle_offset_secs
        ));
    }
    sessions_json.push(']');

    let step1 = REPORT_TEMPLATE.replace(FONT_MARKER, &font_b64);
    let step2 = replace_between(&step1, META_START, META_END, &meta_json);
    replace_between(&step2, SESSIONS_START, SESSIONS_END, &sessions_json)
}

fn replace_between(template: &str, start_marker: &str, end_marker: &str, value: &str) -> String {
    if let Some(s_idx) = template.find(start_marker) {
        let after_start = s_idx + start_marker.len();
        if let Some(e_rel) = template[after_start..].find(end_marker) {
            let e_end = after_start + e_rel + end_marker.len();
            let mut out = String::with_capacity(template.len() + value.len());
            out.push_str(&template[..s_idx]);
            out.push_str(value);
            out.push_str(&template[e_end..]);
            return out;
        }
    }
    template.to_string()
}

fn append_log_line(path: &Path, line: &str) -> std::io::Result<()> {
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{line}")
}

fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("offdesk");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

fn local_epoch_secs_from_parts(
    year: i32,
    month: u8,
    day: u8,
    hour: u16,
    minute: u16,
    second: u16,
) -> i64 {
    let days = gregorian_to_jdn(year, month, day) - JDN_1970;
    days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second)
}

fn local_epoch_secs() -> i64 {
    let st = unsafe { GetLocalTime() };
    local_epoch_secs_from_parts(
        i32::from(st.wYear),
        st.wMonth as u8,
        st.wDay as u8,
        st.wHour,
        st.wMinute,
        st.wSecond,
    )
}

fn format_local_now(persian_report: bool) -> String {
    let st = unsafe { GetLocalTime() };
    if persian_report {
        return format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
        );
    }
    const MONTHS_US: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month_idx = usize::from(st.wMonth).saturating_sub(1).min(11);
    let (h12, ampm) = match st.wHour {
        0 => (12, "AM"),
        1..=11 => (st.wHour, "AM"),
        12 => (12, "PM"),
        _ => (st.wHour - 12, "PM"),
    };
    format!(
        "{} {}, {}, {}:{:02} {}",
        MONTHS_US[month_idx], st.wDay, st.wYear, h12, st.wMinute, ampm
    )
}

fn escape_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_standard_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"OffDesk"), "T2ZmRGVzaw==");
    }

    #[test]
    fn merges_heartbeats_and_compacts_sessions_log() {
        let raw = "\
C 1000 1600 240
S 2000-42 2000 360
H 2000-42 2060
H 2000-42 2120
S 3000-99 3000 180
H 3000-99 3060
E 3000-99 3500
";
        let parsed = parse_sessions_log(raw);
        assert_eq!(
            parsed,
            vec![
                SessionRecord {
                    start_epoch: 1000,
                    end_epoch: 1600,
                    idle_offset_secs: 240,
                },
                SessionRecord {
                    start_epoch: 2000,
                    end_epoch: 2120,
                    idle_offset_secs: 360,
                },
                SessionRecord {
                    start_epoch: 3000,
                    end_epoch: 3500,
                    idle_offset_secs: 180,
                },
            ]
        );

        let compacted = serialize_compacted_log(&parsed);
        assert_eq!(parse_sessions_log(&compacted), parsed);
    }

    #[test]
    fn renders_html_with_embedded_font_and_sessions() {
        let sessions = vec![SessionRecord {
            start_epoch: local_epoch_secs_from_parts(2026, 11, 28, 10, 0, 0),
            end_epoch: local_epoch_secs_from_parts(2026, 11, 28, 11, 30, 0),
            idle_offset_secs: 360,
        }];
        let html_en = render_report_html(&sessions, "Behrouz", "DESKTOP-01", "Nov 28, 2026, 12:00 PM", false);
        assert!(!html_en.contains(FONT_MARKER));
        assert!(!html_en.contains(META_START));
        assert!(!html_en.contains(SESSIONS_START));
        assert!(html_en.contains("lang=\"en-US\" dir=\"ltr\""));
        assert!(html_en.contains("\"user\":\"Behrouz\""));
        assert!(html_en.contains("\"persian\":false"));
        assert!(html_en.contains("\"o\":360"));

        let html_fa = render_report_html(&sessions, "Behrouz", "DESKTOP-01", "2026-11-28 12:00", true);
        assert!(html_fa.contains("\"persian\":true"));
    }
}