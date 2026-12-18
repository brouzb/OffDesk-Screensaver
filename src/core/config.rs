use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Persistent user preferences for the OffDesk screensaver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffDeskConfig {
    /// Automatically initialize timer from Windows Screen Saver idle wait time (`SPI_GETSCREENSAVETIMEOUT`).
    pub auto_windows_idle_offset: bool,
    /// Optional manual starting offset added to elapsed away time (in minutes) when auto mode is off or unavailable.
    pub start_offset_minutes: u32,
    /// Enables gentle pixel-shift animation to protect OLED/IPS panels.
    pub drift_enabled: bool,
    /// Interval between smooth drift transitions (in seconds).
    pub drift_interval_secs: u32,
    /// Show the Persian (Jalali) date in the bottom pill (off by default).
    pub show_persian_date: bool,
    /// Show the Gregorian date in the bottom pill.
    pub show_gregorian_date: bool,
    /// Show seconds (`HH:MM:SS` vs `HH:MM`) on the main stopwatch.
    pub show_seconds: bool,
    /// Show the current live wall-clock time (`HH:MM`) alongside away duration.
    pub show_current_time: bool,
    /// Use Persian numerals (`۰-۹`) for the Persian date day.
    pub persian_digits: bool,
    /// Upper badge label (defaults to `"AWAY TIME"`).
    pub badge_text: String,
    /// Dismiss screensaver on mouse movement (disabled by default; keyboard only).
    pub exit_on_mouse_move: bool,
    /// Dismiss screensaver on mouse clicks/wheel (disabled by default; keyboard only).
    pub exit_on_mouse_click: bool,
    /// Mouse movement distance in pixels required to dismiss the screensaver when enabled.
    pub mouse_exit_threshold_px: i32,
    /// Generate the HTML activity report in Persian (RTL + Jalali calendar); defaults to American English (en-US).
    pub persian_report: bool,
    /// Automatically create/update an `OffDesk Report.lnk` shortcut on the user's Windows Desktop.
    pub desktop_report_shortcut: bool,
    /// Optional folder path for saving `report.html` and `sessions.log` (empty = default Documents\OffDesk Reports).
    pub report_dir: String,
}

impl Default for OffDeskConfig {
    fn default() -> Self {
        Self {
            auto_windows_idle_offset: true,
            start_offset_minutes: 0,
            drift_enabled: true,
            drift_interval_secs: 25,
            show_persian_date: false,
            show_gregorian_date: true,
            show_seconds: true,
            show_current_time: true,
            persian_digits: true,
            badge_text: "AWAY TIME".to_string(),
            exit_on_mouse_move: false,
            exit_on_mouse_click: false,
            mouse_exit_threshold_px: 25,
            persian_report: false,
            desktop_report_shortcut: true,
            report_dir: String::new(),
        }
    }
}

impl OffDeskConfig {
    /// Returns `%APPDATA%\OffDesk\offdesk.cfg` on Windows (or a fallback path).
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("OffDesk").join("offdesk.cfg"))
    }

    /// Returns the default report directory (`%USERPROFILE%\Documents\OffDesk Reports`, writable without Admin).
    pub fn default_report_dir() -> Option<PathBuf> {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|dir| dir.join("Documents").join("OffDesk Reports"))
            .or_else(|| {
                Self::default_path().and_then(|p| p.parent().map(|d| d.join("Reports")))
            })
    }

    /// Resolves the active report directory (custom `report_dir` if non-empty, otherwise `default_report_dir`).
    pub fn resolved_report_dir(&self) -> Option<PathBuf> {
        let trimmed = self.report_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
        Self::default_report_dir()
    }

    pub fn load_default() -> Self {
        Self::default_path()
            .map(|p| Self::load_from_path(&p))
            .unwrap_or_default()
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => Self::deserialize(&raw),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("cfg.tmp");
        fs::write(&tmp, self.serialize())?;
        fs::rename(&tmp, path)
    }

    pub fn serialize(&self) -> String {
        let sanitized_badge = self.badge_text.replace(['\r', '\n'], " ");
        let sanitized_report_dir = self.report_dir.replace(['\r', '\n'], "").trim().to_string();
        format!(
            "# OffDesk Screensaver Configuration\n\
             config_version=1\n\
             auto_windows_idle_offset={}\n\
             start_offset_minutes={}\n\
             drift_enabled={}\n\
             drift_interval_secs={}\n\
             show_persian_date={}\n\
             show_gregorian_date={}\n\
             show_seconds={}\n\
             show_current_time={}\n\
             persian_digits={}\n\
             badge_text={}\n\
             exit_on_mouse_move={}\n\
             exit_on_mouse_click={}\n\
             mouse_exit_threshold_px={}\n\
             persian_report={}\n\
             desktop_report_shortcut={}\n\
             report_dir={}\n",
            self.auto_windows_idle_offset,
            self.start_offset_minutes,
            self.drift_enabled,
            self.drift_interval_secs,
            self.show_persian_date,
            self.show_gregorian_date,
            self.show_seconds,
            self.show_current_time,
            self.persian_digits,
            sanitized_badge,
            self.exit_on_mouse_move,
            self.exit_on_mouse_click,
            self.mouse_exit_threshold_px,
            self.persian_report,
            self.desktop_report_shortcut,
            sanitized_report_dir,
        )
    }

    pub fn deserialize(input: &str) -> Self {
        let mut cfg = Self::default();
        for line in input.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, val)) = trimmed.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = val.trim();
            match key {
                "auto_windows_idle_offset" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.auto_windows_idle_offset = v;
                    }
                }
                "start_offset_minutes" => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.start_offset_minutes = v.min(100_000);
                    }
                }
                "drift_enabled" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.drift_enabled = v;
                    }
                }
                "drift_interval_secs" => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.drift_interval_secs = v.clamp(5, 3600);
                    }
                }
                "show_persian_date" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_persian_date = v;
                    }
                }
                "show_gregorian_date" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_gregorian_date = v;
                    }
                }
                "show_seconds" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_seconds = v;
                    }
                }
                "show_current_time" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.show_current_time = v;
                    }
                }
                "persian_digits" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.persian_digits = v;
                    }
                }
                "badge_text" => {
                    if !val.is_empty() {
                        cfg.badge_text = val.chars().take(40).collect();
                    }
                }
                "exit_on_mouse_move" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.exit_on_mouse_move = v;
                    }
                }
                "exit_on_mouse_click" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.exit_on_mouse_click = v;
                    }
                }
                "mouse_exit_threshold_px" => {
                    if let Ok(v) = val.parse::<i32>() {
                        cfg.mouse_exit_threshold_px = v.clamp(1, 500);
                    }
                }
                "persian_report" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.persian_report = v;
                    }
                }
                "desktop_report_shortcut" => {
                    if let Ok(v) = val.parse::<bool>() {
                        cfg.desktop_report_shortcut = v;
                    }
                }
                "report_dir" => {
                    cfg.report_dir = val.chars().take(260).collect();
                }
                _ => {}
            }
        }
        cfg
    }
}

/// Appends a timestamped diagnostic line to `%APPDATA%\OffDesk\offdesk.log` (rotating above 256 KB).
pub fn log_line(msg: &str) {
    let Some(dir) = OffDeskConfig::default_path().and_then(|p| p.parent().map(Path::to_path_buf))
    else {
        return;
    };
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("offdesk.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() > 256_000) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_serialize_and_deserialize() {
        let cfg = OffDeskConfig {
            auto_windows_idle_offset: false,
            start_offset_minutes: 15,
            drift_enabled: false,
            drift_interval_secs: 45,
            show_persian_date: true,
            show_gregorian_date: false,
            show_seconds: false,
            show_current_time: false,
            persian_digits: false,
            badge_text: "FOCUS BREAK".to_string(),
            exit_on_mouse_move: true,
            exit_on_mouse_click: true,
            mouse_exit_threshold_px: 40,
            persian_report: true,
            desktop_report_shortcut: false,
            report_dir: r"C:\Users\Demo\Documents\OffDesk Reports".to_string(),
        };
        let encoded = cfg.serialize();
        let decoded = OffDeskConfig::deserialize(&encoded);
        assert_eq!(cfg, decoded);
    }

    #[test]
    fn defaults_disable_persian_date_and_mouse_exit() {
        let defaults = OffDeskConfig::default();
        assert!(!defaults.show_persian_date);
        assert!(!defaults.persian_report);
        assert!(defaults.desktop_report_shortcut);
        assert!(!defaults.exit_on_mouse_move);
        assert!(!defaults.exit_on_mouse_click);
        assert!(defaults.show_current_time);
        assert!(defaults.show_seconds);
    }

    #[test]
    fn clamps_extreme_and_invalid_values() {
        let raw =
            "drift_interval_secs=1\nmouse_exit_threshold_px=99999\nbadge_text=\ninvalid_line\n";
        let cfg = OffDeskConfig::deserialize(raw);
        assert_eq!(cfg.drift_interval_secs, 5);
        assert_eq!(cfg.mouse_exit_threshold_px, 500);
        assert_eq!(cfg.badge_text, "AWAY TIME");
    }
}
