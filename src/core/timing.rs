use std::f64::consts::PI;
use std::time::Duration;

/// Formats elapsed away duration without wrapping at 24 hours.
///
/// Examples:
/// - `0` secs with `show_seconds = true` -> `"00:00:00"`
/// - `25h 03m 09s` with `show_seconds = true` -> `"25:03:09"`
/// - `1h 05m` with `show_seconds = false` -> `"01:05"`
pub fn format_elapsed(elapsed: Duration, show_seconds: bool) -> String {
    let total_secs = elapsed.as_secs();
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;

    if show_seconds {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}")
    }
}

/// Formats 24-hour local wall-clock time as `HH:MM:SS` or `HH:MM`.
pub fn format_clock_time(hour: u16, minute: u16, second: u16, show_seconds: bool) -> String {
    if show_seconds {
        format!("{:02}:{:02}:{:02}", hour % 24, minute % 60, second % 60)
    } else {
        format!("{:02}:{:02}", hour % 24, minute % 60)
    }
}

/// Resolves the initial stopwatch offset:
/// when `auto_from_windows` is enabled and Windows reports an active screensaver wait timeout,
/// the stopwatch starts from that idle duration (e.g. `4 min -> 00:04:00`) so the user sees
/// total away time since they left the PC; otherwise falls back to `manual_offset_minutes`.
pub fn resolve_initial_offset(
    auto_from_windows: bool,
    windows_timeout_secs: Option<u32>,
    manual_offset_minutes: u32,
) -> Duration {
    if auto_from_windows {
        if let Some(secs) = windows_timeout_secs.filter(|&s| s > 0) {
            return Duration::from_secs(u64::from(secs));
        }
    }
    Duration::from_secs(u64::from(manual_offset_minutes) * 60)
}

/// Computes smooth sine-eased opacity oscillation between `min_opacity` and `max_opacity`.
///
/// Matches WPF `SineEase` (`EaseInOut`, `AutoReverse = true`, `Duration = 1.5s`, i.e., `half_period = 1.5s`).
pub fn sine_pulse_opacity(
    elapsed_secs: f64,
    half_period_secs: f64,
    min_opacity: f32,
    max_opacity: f32,
) -> f32 {
    if half_period_secs <= 0.0 {
        return max_opacity;
    }
    let phase = (elapsed_secs / half_period_secs) * PI;
    // Cosine starts at +1 (max_opacity) at t=0, smoothly drops to -1 (min_opacity) at half_period.
    let norm = 0.5 * (1.0 + phase.cos());
    min_opacity + (max_opacity - min_opacity) * (norm as f32)
}

/// Quintic Ease-In-Out curve matching WPF `QuinticEase { EasingMode = EaseInOut }`.
pub fn quintic_ease_in_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        16.0 * t * t * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(5) / 2.0
    }
}

/// Lightweight deterministic PRNG (`xorshift64`) to avoid bringing in the `rand` crate.
#[derive(Debug, Clone)]
struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range_inclusive(&mut self, min: i32, max: i32) -> i32 {
        let span = (max - min + 1) as u64;
        min + (self.next_u64() % span) as i32
    }
}

/// Smooth OLED/IPS burn-in protection drift animator.
#[derive(Debug, Clone)]
pub struct DriftAnimator {
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    transition_start_secs: f64,
    last_trigger_secs: f64,
    interval_secs: f64,
    transition_duration_secs: f64,
    max_x: i32,
    max_y: i32,
    rng: XorShift64,
}

impl DriftAnimator {
    pub fn new(interval_secs: u32, seed: u64) -> Self {
        Self {
            from_x: 0.0,
            from_y: 0.0,
            to_x: 0.0,
            to_y: 0.0,
            transition_start_secs: 0.0,
            last_trigger_secs: 0.0,
            interval_secs: interval_secs.max(5) as f64,
            transition_duration_secs: 6.0,
            max_x: 90,
            max_y: 60,
            rng: XorShift64::new(seed),
        }
    }

    /// Evaluates current `(x, y)` offset in logical pixels at monotonic `elapsed_secs`.
    pub fn sample(&mut self, elapsed_secs: f64, enabled: bool) -> (f32, f32) {
        if !enabled {
            return (0.0, 0.0);
        }

        if elapsed_secs - self.last_trigger_secs >= self.interval_secs {
            let (cur_x, cur_y) = self.eval_at(elapsed_secs);
            self.from_x = cur_x;
            self.from_y = cur_y;
            self.to_x = self.rng.gen_range_inclusive(-self.max_x, self.max_x) as f64;
            self.to_y = self.rng.gen_range_inclusive(-self.max_y, self.max_y) as f64;
            self.transition_start_secs = elapsed_secs;
            self.last_trigger_secs = elapsed_secs;
        }

        let (x, y) = self.eval_at(elapsed_secs);
        (x as f32, y as f32)
    }

    fn eval_at(&self, elapsed_secs: f64) -> (f64, f64) {
        let dt = elapsed_secs - self.transition_start_secs;
        let progress = (dt / self.transition_duration_secs).clamp(0.0, 1.0);
        let eased = quintic_ease_in_out(progress);
        let x = self.from_x + (self.to_x - self.from_x) * eased;
        let y = self.from_y + (self.to_y - self.from_y) * eased;
        (x, y)
    }
}

/// Smooth cubic ease-out progress `[0.0..=1.0]` for the cinema fade-in and subtle zoom.
pub fn entrance_ease(elapsed_secs: f64, duration_secs: f64) -> f32 {
    if duration_secs <= 0.0 {
        return 1.0;
    }
    let t = (elapsed_secs / duration_secs).clamp(0.0, 1.0);
    let inv = 1.0 - t;
    (1.0 - inv * inv * inv) as f32
}

/// Gentle 1-second organic breathing opacity for stopwatch colons (`0.48..=1.0`).
pub fn colon_breath_opacity(elapsed_secs: f64) -> f32 {
    let wave = 0.5 * (1.0 + (elapsed_secs * 2.0 * PI).cos());
    0.48 + 0.52 * (wave as f32)
}

/// Linearly interpolates two `0xRRGGBB` colors by `t` in `[0.0..=1.0]`.
pub fn lerp_rgb(c1: u32, c2: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let r1 = ((c1 >> 16) & 0xFF) as f32;
    let g1 = ((c1 >> 8) & 0xFF) as f32;
    let b1 = (c1 & 0xFF) as f32;

    let r2 = ((c2 >> 16) & 0xFF) as f32;
    let g2 = ((c2 >> 8) & 0xFF) as f32;
    let b2 = (c2 & 0xFF) as f32;

    let r = (r1 + (r2 - r1) * t).round().clamp(0.0, 255.0) as u32;
    let g = (g1 + (g2 - g1) * t).round().clamp(0.0, 255.0) as u32;
    let b = (b1 + (b2 - b1) * t).round().clamp(0.0, 255.0) as u32;

    (r << 16) | (g << 8) | b
}

/// Returns `(primary_hex, secondary_hex)` ambient aura colors evolving with away duration:
/// 0-15m Apple Blue -> 15-60m Calm Teal -> 1-3h Warm Amber -> 3h+ Midnight Indigo.
pub fn circadian_aura_colors(total_away_secs: f64) -> (u32, u32) {
    let s = total_away_secs.max(0.0);
    const BLUE: (u32, u32) = (0x0071E3, 0x0A84FF);
    const TEAL: (u32, u32) = (0x0A84FF, 0x30B0C7);
    const AMBER: (u32, u32) = (0xFF9F0A, 0xFF6B00);
    const INDIGO: (u32, u32) = (0x5E5CE6, 0x38A3FF);

    if s < 900.0 {
        let t = (s / 900.0) as f32;
        (lerp_rgb(BLUE.0, TEAL.0, t), lerp_rgb(BLUE.1, TEAL.1, t))
    } else if s < 3600.0 {
        let t = ((s - 900.0) / 2700.0) as f32;
        (lerp_rgb(TEAL.0, AMBER.0, t), lerp_rgb(TEAL.1, AMBER.1, t))
    } else if s < 10_800.0 {
        let t = ((s - 3600.0) / 7200.0) as f32;
        (lerp_rgb(AMBER.0, INDIGO.0, t), lerp_rgb(AMBER.1, INDIGO.1, t))
    } else {
        INDIGO
    }
}

/// Per-character rolling transition snapshot for Apple StandBy-style odometer digits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigitSlot {
    pub prev: char,
    pub curr: char,
    /// Quintic-eased progress in `[0.0..=1.0]` (`1.0` = settled on `curr`).
    pub progress: f32,
}

/// Tracks individual character transitions across stopwatch ticks for smooth vertical rolling.
#[derive(Debug, Clone)]
pub struct DigitRoller {
    slots: Vec<DigitSlot>,
    transition_starts: Vec<f64>,
    duration_secs: f64,
}

impl DigitRoller {
    pub fn new(duration_secs: f64) -> Self {
        Self {
            slots: Vec::new(),
            transition_starts: Vec::new(),
            duration_secs: duration_secs.max(0.05),
        }
    }

    pub fn update(&mut self, text: &str, now_secs: f64) -> Vec<DigitSlot> {
        let chars: Vec<char> = text.chars().collect();
        if self.slots.len() != chars.len() {
            self.slots = chars
                .iter()
                .map(|&ch| DigitSlot {
                    prev: ch,
                    curr: ch,
                    progress: 1.0,
                })
                .collect();
            self.transition_starts = vec![now_secs - self.duration_secs; chars.len()];
            return self.slots.clone();
        }

        for (idx, &ch) in chars.iter().enumerate() {
            if self.slots[idx].curr != ch {
                self.slots[idx].prev = self.slots[idx].curr;
                self.slots[idx].curr = ch;
                self.transition_starts[idx] = now_secs;
            }
            let dt = (now_secs - self.transition_starts[idx]).max(0.0);
            let t = (dt / self.duration_secs).clamp(0.0, 1.0);
            self.slots[idx].progress = quintic_ease_in_out(t) as f32;
        }

        self.slots.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_elapsed_beyond_24_hours() {
        assert_eq!(format_elapsed(Duration::from_secs(0), true), "00:00:00");
        assert_eq!(format_elapsed(Duration::from_secs(3661), true), "01:01:01");
        assert_eq!(
            format_elapsed(Duration::from_secs(25 * 3600 + 3 * 60 + 9), true),
            "25:03:09"
        );
        assert_eq!(format_elapsed(Duration::from_secs(3661), false), "01:01");
    }

    #[test]
    fn pulse_bounds_are_respected() {
        assert!((sine_pulse_opacity(0.0, 1.5, 0.35, 1.0) - 1.0).abs() < 1e-5);
        assert!((sine_pulse_opacity(1.5, 1.5, 0.35, 1.0) - 0.35).abs() < 1e-5);
        assert!((sine_pulse_opacity(3.0, 1.5, 0.35, 1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn drift_animator_stays_within_safe_bounds() {
        let mut drift = DriftAnimator::new(25, 42);
        assert_eq!(drift.sample(0.0, true), (0.0, 0.0));
        for step in 1..=20 {
            let (x, y) = drift.sample(step as f64 * 10.0, true);
            assert!((-90.0..=90.0).contains(&x));
            assert!((-60.0..=60.0).contains(&y));
        }
        assert_eq!(drift.sample(50.0, false), (0.0, 0.0));
    }

    #[test]
    fn resolves_initial_offset_from_windows_or_manual_fallback() {
        assert_eq!(
            resolve_initial_offset(true, Some(240), 10),
            Duration::from_secs(240)
        );
        assert_eq!(
            resolve_initial_offset(true, Some(0), 5),
            Duration::from_secs(300)
        );
        assert_eq!(
            resolve_initial_offset(true, None, 5),
            Duration::from_secs(300)
        );
        assert_eq!(
            resolve_initial_offset(false, Some(240), 7),
            Duration::from_secs(420)
        );
    }

    #[test]
    fn entrance_and_colon_breath_respect_bounds() {
        assert!((entrance_ease(0.0, 0.48) - 0.0).abs() < 1e-5);
        assert!((entrance_ease(0.48, 0.48) - 1.0).abs() < 1e-5);
        assert!((entrance_ease(2.0, 0.48) - 1.0).abs() < 1e-5);

        assert!((colon_breath_opacity(0.0) - 1.0).abs() < 1e-5);
        assert!((colon_breath_opacity(0.5) - 0.48).abs() < 1e-5);
        assert!((colon_breath_opacity(1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn circadian_palette_evolves_across_away_phases() {
        assert_eq!(circadian_aura_colors(0.0), (0x0071E3, 0x0A84FF));
        assert_eq!(circadian_aura_colors(900.0), (0x0A84FF, 0x30B0C7));
        assert_eq!(circadian_aura_colors(3600.0), (0xFF9F0A, 0xFF6B00));
        assert_eq!(circadian_aura_colors(10_800.0), (0x5E5CE6, 0x38A3FF));
        assert_eq!(circadian_aura_colors(50_000.0), (0x5E5CE6, 0x38A3FF));
    }

    #[test]
    fn digit_roller_animates_only_changed_digits() {
        let mut roller = DigitRoller::new(0.4);
        let s0 = roller.update("00:04:59", 10.0);
        assert_eq!(s0.len(), 8);
        assert!(s0.iter().all(|d| (d.progress - 1.0).abs() < 1e-5));

        let s1 = roller.update("00:05:00", 11.0);
        // Unchanged prefix remains settled
        assert_eq!(s1[0].curr, '0');
        assert!((s1[0].progress - 1.0).abs() < 1e-5);
        // Changed digits start rolling at progress 0.0
        assert_eq!((s1[4].prev, s1[4].curr), ('4', '5'));
        assert!((s1[4].progress - 0.0).abs() < 1e-5);
        assert_eq!((s1[7].prev, s1[7].curr), ('9', '0'));

        // Halfway through transition
        let s_mid = roller.update("00:05:00", 11.2);
        assert!((s_mid[7].progress - 0.5).abs() < 1e-5);

        // Settled after duration
        let s_done = roller.update("00:05:00", 11.5);
        assert!(s_done.iter().all(|d| (d.progress - 1.0).abs() < 1e-5));
    }

    #[test]
    fn formats_wall_clock_24h() {
        assert_eq!(format_clock_time(0, 5, 9, true), "00:05:09");
        assert_eq!(format_clock_time(17, 42, 0, true), "17:42:00");
        assert_eq!(format_clock_time(23, 59, 59, false), "23:59");
    }
}
