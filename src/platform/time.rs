use std::time::Duration;

use windows::core::BOOL;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETSCREENSAVEACTIVE, SPI_GETSCREENSAVETIMEOUT,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::core::calendar::{GregorianDate, Weekday};

/// Reads the current local wall-clock date via Win32 `GetLocalTime`.
pub fn local_gregorian_date() -> GregorianDate {
    let st = unsafe { GetLocalTime() };
    GregorianDate {
        year: i32::from(st.wYear),
        month: st.wMonth as u8,
        day: st.wDay as u8,
        weekday: Weekday::from_win32(st.wDayOfWeek),
    }
}

/// Reads the current local wall-clock `(hour, minute, second)` via Win32 `GetLocalTime`.
pub fn local_clock_hms() -> (u16, u16, u16) {
    let st = unsafe { GetLocalTime() };
    (st.wHour, st.wMinute, st.wSecond)
}

/// Queries actual idle duration since the last keyboard/mouse input in this session.
pub fn idle_since_last_input() -> Option<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(u64::from(
        now.wrapping_sub(info.dwTime),
    )))
}

/// Queries Windows' configured screensaver idle timeout in seconds (if screensaver is active).
pub fn windows_screensaver_timeout_secs() -> Option<u32> {
    let mut active = BOOL(0);
    let active_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVEACTIVE,
            0,
            Some((&raw mut active).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if !active_ok || !active.as_bool() {
        return None;
    }

    let mut timeout_secs: u32 = 0;
    let timeout_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVETIMEOUT,
            0,
            Some((&raw mut timeout_secs).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if timeout_ok && timeout_secs > 0 {
        Some(timeout_secs)
    } else {
        None
    }
}

/// Produces a fast non-zero seed from current Win32 local time + milliseconds.
pub fn system_time_seed() -> u64 {
    let st = unsafe { GetLocalTime() };
    let v = (u64::from(st.wMilliseconds) << 40)
        ^ (u64::from(st.wSecond) << 32)
        ^ (u64::from(st.wMinute) << 24)
        ^ (u64::from(st.wHour) << 16)
        ^ u64::from(st.wDayOfWeek)
        ^ u64::from(st.wYear);
    if v == 0 {
        0x517C_C1B7_2722_0A95
    } else {
        v
    }
}