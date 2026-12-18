use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, EnumDisplayMonitors, FillRect,
    GetMonitorInfoW, InvalidateRect, SetBkMode, SetTextColor, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    HBRUSH, HDC, HMONITOR, MONITORINFO, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsWindow, KillTimer, LoadCursorW, LoadIconW,
    PostQuitMessage, RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW, ShowCursor,
    ShowWindow, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, HICON, IDC_ARROW,
    MONITORINFOF_PRIMARY, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_ACTIVATEAPP, WM_CREATE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    SC_CLOSE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONDOWN,
    WM_SETCURSOR, WM_SIZE, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_CHILD,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::core::calendar::{format_gregorian_date_only, format_jalali_finglish};
use crate::core::config::OffDeskConfig;
use crate::core::timing::{
    format_clock_time, format_elapsed, resolve_initial_offset, sine_pulse_opacity, DigitRoller,
    DigitSlot, DriftAnimator,
};
use crate::platform::history::SessionLogger;
use crate::platform::time::{
    idle_since_last_input, local_clock_hms, local_gregorian_date, system_time_seed,
    windows_screensaver_timeout_secs,
};

const CLASS_NAME: PCWSTR = w!("OffDeskScreensaverWindowClass");
const TIMER_ID: usize = 1;
const FRAME_INTERVAL_MS: u32 = 33; // ~30 FPS for smooth drift & pulse animations with lower CPU/GPU load
const SC_SCREENSAVE: u32 = 0xF140;

/// Snapshot of state computed per frame for rendering.
#[derive(Debug, Clone)]
pub struct RenderFrame {
    pub is_primary: bool,
    pub is_preview: bool,
    pub dpi: u32,
    pub stopwatch_text: String,
    pub current_time: Option<(String, u16, u16)>,
    pub badge_text: String,
    pub weekday_label: Option<String>,
    pub persian_date: Option<String>,
    pub gregorian_date: Option<String>,
    pub dot_opacity: f32,
    pub drift_x: f32,
    pub drift_y: f32,
    pub elapsed_anim_secs: f64,
    pub total_away_secs: f64,
    pub digit_slots: Vec<DigitSlot>,
    pub report_hint: Option<String>,
}

fn format_report_hint(config: &OffDeskConfig) -> Option<String> {
    let dir = config.resolved_report_dir()?;
    let full = dir.to_string_lossy().into_owned();
    let trimmed = full.trim_end_matches(['\\', '/']);
    let display_dir = if let Ok(profile) = std::env::var("USERPROFILE") {
        let p_trim = profile.trim_end_matches(['\\', '/']);
        if trimmed.len() > p_trim.len()
            && trimmed
                .get(..p_trim.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(p_trim))
            && trimmed
                .as_bytes()
                .get(p_trim.len())
                .is_some_and(|&b| b == b'\\' || b == b'/')
        {
            trimmed[p_trim.len() + 1..].to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };
    if config.desktop_report_shortcut {
        Some(format!(
            "Activity report: Desktop \"OffDesk Report\"  \u{00B7}  {display_dir}\\report.html"
        ))
    } else {
        Some(format!("Activity report: {display_dir}\\report.html"))
    }
}

/// Pluggable rendering backend (Phase 2: GDI baseline, Phase 3: Direct2D + DirectWrite).
pub trait ScreenRenderer {
    fn attach_window(&mut self, hwnd: HWND, is_primary: bool);
    fn resize(&mut self, hwnd: HWND, width: u32, height: u32, dpi: u32);
    fn paint(&mut self, hwnd: HWND, frame: &RenderFrame);
    fn detach_window(&mut self, hwnd: HWND);
}

/// Minimal pure-black GDI fallback renderer used during Phase 2 before Direct2D lands.
#[derive(Default)]
pub struct GdiBaselineRenderer;

impl ScreenRenderer for GdiBaselineRenderer {
    fn attach_window(&mut self, _hwnd: HWND, _is_primary: bool) {}
    fn resize(&mut self, _hwnd: HWND, _width: u32, _height: u32, _dpi: u32) {}

    fn paint(&mut self, hwnd: HWND, frame: &RenderFrame) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let black = CreateSolidBrush(COLORREF(0x0000_0000));
                FillRect(hdc, &rc, black);
                let _ = DeleteObject(black.into());

                if frame.is_primary {
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, COLORREF(0x00FF_FFFF));
                    let mut text: Vec<u16> = frame.stopwatch_text.encode_utf16().collect();
                    let _ = DrawTextW(
                        hdc,
                        &mut text,
                        &mut rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
            let _ = EndPaint(hwnd, &ps);
        }
    }

    fn detach_window(&mut self, _hwnd: HWND) {}
}

#[derive(Debug, Clone, Copy)]
struct MonitorRect {
    rect: RECT,
    is_primary: bool,
}

struct AppState {
    config: OffDeskConfig,
    start_instant: Instant,
    initial_offset: Duration,
    drift: DriftAnimator,
    digit_roller: DigitRoller,
    is_preview: bool,
    initial_cursor: Option<POINT>,
    exiting: bool,
    windows: Vec<HWND>,
    renderer: Box<dyn ScreenRenderer>,
    session: Option<SessionLogger>,
}

impl AppState {
    fn new(
        config: OffDeskConfig,
        is_preview: bool,
        initial_cursor: Option<POINT>,
        renderer: Box<dyn ScreenRenderer>,
        record_history: bool,
    ) -> Self {
        let initial_offset = if config.auto_windows_idle_offset {
            idle_since_last_input().unwrap_or_else(|| {
                resolve_initial_offset(
                    true,
                    windows_screensaver_timeout_secs(),
                    config.start_offset_minutes,
                )
            })
        } else {
            resolve_initial_offset(false, None, config.start_offset_minutes)
        };
        let session = if record_history && !is_preview {
            config
                .resolved_report_dir()
                .and_then(|dir| SessionLogger::start(dir, initial_offset.as_secs()))
        } else {
            None
        };
        let drift = DriftAnimator::new(config.drift_interval_secs, system_time_seed());
        let digit_roller = DigitRoller::new(0.36);
        Self {
            config,
            start_instant: Instant::now(),
            initial_offset,
            drift,
            digit_roller,
            is_preview,
            initial_cursor,
            exiting: false,
            windows: Vec::new(),
            renderer,
            session,
        }
    }

    fn build_frame(&mut self, is_primary: bool, dpi: u32) -> RenderFrame {
        if is_primary && !self.is_preview {
            if let Some(session) = self.session.as_mut() {
                session.heartbeat();
            }
        }
        let elapsed_real = self.start_instant.elapsed();
        let total_elapsed = elapsed_real + self.initial_offset;
        let secs = elapsed_real.as_secs_f64();

        let (drift_x, drift_y) = if is_primary && !self.is_preview {
            self.drift.sample(secs, self.config.drift_enabled)
        } else {
            (0.0, 0.0)
        };

        let dot_opacity = sine_pulse_opacity(secs, 1.5, 0.35, 1.0);
        let today = local_gregorian_date();

        let persian_date = self
            .config
            .show_persian_date
            .then(|| format_jalali_finglish(today));
        let gregorian_date = self
            .config
            .show_gregorian_date
            .then(|| format_gregorian_date_only(today));
        let weekday_label = (persian_date.is_some() || gregorian_date.is_some())
            .then(|| today.weekday.english_name().to_ascii_uppercase());

        let stopwatch_text = format_elapsed(total_elapsed, self.config.show_seconds);
        let current_time = self.config.show_current_time.then(|| {
            let (hour, minute, second) = local_clock_hms();
            (
                format_clock_time(hour, minute, second, self.config.show_seconds),
                hour,
                minute,
            )
        });
        let digit_slots = if is_primary {
            self.digit_roller.update(&stopwatch_text, secs)
        } else {
            Vec::new()
        };

        RenderFrame {
            is_primary,
            is_preview: self.is_preview,
            dpi,
            stopwatch_text,
            current_time,
            badge_text: self.config.badge_text.clone(),
            weekday_label,
            persian_date,
            gregorian_date,
            dot_opacity,
            drift_x,
            drift_y,
            elapsed_anim_secs: secs,
            total_away_secs: total_elapsed.as_secs_f64(),
            digit_slots,
            report_hint: (is_primary && !self.is_preview)
                .then(|| format_report_hint(&self.config))
                .flatten(),
        }
    }

    fn request_exit(&mut self) {
        if self.is_preview || self.exiting {
            return;
        }
        self.exiting = true;
        unsafe {
            PostQuitMessage(0);
        }
    }
}

struct WindowUserData {
    state: Rc<RefCell<AppState>>,
    is_primary: bool,
}

/// Checks whether mouse movement from `initial` to `current` exceeds `threshold_px`.
pub fn should_exit_on_mouse_move(
    initial: (i32, i32),
    current: (i32, i32),
    threshold_px: i32,
) -> bool {
    (current.0 - initial.0).abs() > threshold_px || (current.1 - initial.1).abs() > threshold_px
}

/// Enables Per-Monitor DPI Awareness v2 (safe to call once at startup).
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Runs the fullscreen screensaver across all connected monitors (`/s`).
pub fn run_fullscreen(
    config: OffDeskConfig,
    renderer: Box<dyn ScreenRenderer>,
    record_history: bool,
) -> windows::core::Result<()> {
    enable_dpi_awareness();
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let black_brush = unsafe { CreateSolidBrush(COLORREF(0x0000_0000)) };
    register_window_class(hinstance, black_brush, true)?;

    let mut initial_cursor = POINT::default();
    let cursor_opt = unsafe {
        GetCursorPos(&mut initial_cursor)
            .ok()
            .map(|()| initial_cursor)
    };

    let monitors = enumerate_monitors();
    let state = Rc::new(RefCell::new(AppState::new(
        config,
        false,
        cursor_opt,
        renderer,
        record_history,
    )));

    unsafe {
        ShowCursor(false);
    }

    for mon in monitors {
        let width = mon.rect.right - mon.rect.left;
        let height = mon.rect.bottom - mon.rect.top;
        let data = Box::into_raw(Box::new(WindowUserData {
            state: Rc::clone(&state),
            is_primary: mon.is_primary,
        }));

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS_NAME,
                w!("OffDesk Screensaver"),
                WS_POPUP | WS_VISIBLE,
                mon.rect.left,
                mon.rect.top,
                width,
                height,
                None,
                None,
                Some(hinstance),
                Some(data as *const c_void),
            )?
        };

        state.borrow_mut().windows.push(hwnd);
        if mon.is_primary {
            unsafe {
                SetTimer(Some(hwnd), TIMER_ID, FRAME_INTERVAL_MS, None);
            }
        }
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }

    let result = run_message_loop();

    if let Some(session) = state.borrow_mut().session.take() {
        session.finish();
    }

    let hwnds: Vec<HWND> = state.borrow().windows.clone();
    for hwnd in hwnds {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_ID);
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
        }
    }

    unsafe {
        ShowCursor(true);
        let _ = DeleteObject(black_brush.into());
    }
    result
}

/// Runs miniature preview inside the Windows Screen Saver Settings window (`/p <HWND>`).
pub fn run_preview(
    parent_hwnd: Option<isize>,
    config: OffDeskConfig,
    renderer: Box<dyn ScreenRenderer>,
) -> windows::core::Result<()> {
    let Some(raw_parent) = parent_hwnd else {
        return Ok(());
    };
    let parent = HWND(raw_parent as *mut c_void);
    if unsafe { !IsWindow(Some(parent)).as_bool() } {
        return Ok(());
    }

    enable_dpi_awareness();
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let black_brush = unsafe { CreateSolidBrush(COLORREF(0x0000_0000)) };
    register_window_class(hinstance, black_brush, false)?;

    let mut rc = RECT::default();
    unsafe { GetClientRect(parent, &mut rc)? };
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);

    let state = Rc::new(RefCell::new(AppState::new(
        config, true, None, renderer, false,
    )));
    let data = Box::into_raw(Box::new(WindowUserData {
        state: Rc::clone(&state),
        is_primary: true,
    }));

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            CLASS_NAME,
            w!("OffDesk Preview"),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            width,
            height,
            Some(parent),
            None,
            Some(hinstance),
            Some(data as *const c_void),
        )?
    };

    state.borrow_mut().windows.push(hwnd);
    unsafe {
        SetTimer(Some(hwnd), TIMER_ID, FRAME_INTERVAL_MS, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let result = run_message_loop();
    unsafe {
        let _ = DeleteObject(black_brush.into());
    }
    result
}

pub(crate) fn load_app_icon(hinstance: HINSTANCE) -> HICON {
    // Win32 MAKEINTRESOURCEW(1) passes integer resource ID 1 via pointer value.
    unsafe { LoadIconW(Some(hinstance), PCWSTR(std::ptr::without_provenance(1))) }
        .unwrap_or_default()
}

fn register_window_class(
    hinstance: HINSTANCE,
    bg_brush: HBRUSH,
    hide_cursor: bool,
) -> windows::core::Result<()> {
    let cursor = if hide_cursor {
        Default::default()
    } else {
        unsafe { LoadCursorW(None, IDC_ARROW)? }
    };
    let icon = load_app_icon(hinstance);

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance,
        hIcon: icon,
        hIconSm: icon,
        hCursor: cursor,
        hbrBackground: bg_brush,
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };

    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = unsafe { GetLastError() };
        if err != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut list: Vec<MonitorRect> = Vec::new();
    let ptr = (&raw mut list) as isize;
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_enum_proc), LPARAM(ptr));
    }
    if list.is_empty() {
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        list.push(MonitorRect {
            rect: RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            is_primary: true,
        });
    } else if !list.iter().any(|m| m.is_primary) {
        list[0].is_primary = true;
    }
    list
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> windows::core::BOOL {
    let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorRect>) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmonitor, &raw mut info).as_bool() } {
        list.push(MonitorRect {
            rect: info.rcMonitor,
            is_primary: (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
    }
    true.into()
}

fn run_message_loop() -> windows::core::Result<()> {
    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 == 0 {
            break;
        }
        if ret.0 == -1 {
            return Err(windows::core::Error::from_thread());
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowUserData;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let user_data = unsafe { &*ptr };

    match msg {
        WM_CREATE => {
            user_data
                .state
                .borrow_mut()
                .renderer
                .attach_window(hwnd, user_data.is_primary);
            LRESULT(0)
        }
        WM_SIZE => {
            let width = (lparam.0 & 0xFFFF) as u32;
            let height = ((lparam.0 >> 16) & 0xFFFF) as u32;
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
            user_data
                .state
                .borrow_mut()
                .renderer
                .resize(hwnd, width, height, dpi);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let is_preview = user_data.state.borrow().is_preview;
            if !is_preview {
                unsafe {
                    SetCursor(None);
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut state = user_data.state.borrow_mut();
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
            let frame = state.build_frame(user_data.is_primary, dpi);
            state.renderer.paint(hwnd, &frame);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let mut state = user_data.state.borrow_mut();
            if !state.is_preview {
                state.request_exit();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL => {
            let mut state = user_data.state.borrow_mut();
            if !state.is_preview && state.config.exit_on_mouse_click {
                state.request_exit();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut state = user_data.state.borrow_mut();
            if !state.is_preview && state.config.exit_on_mouse_move {
                let mut current = POINT::default();
                if unsafe { GetCursorPos(&mut current).is_ok() } {
                    if let Some(initial) = state.initial_cursor {
                        let threshold = state.config.mouse_exit_threshold_px;
                        if should_exit_on_mouse_move(
                            (initial.x, initial.y),
                            (current.x, current.y),
                            threshold,
                        ) {
                            state.request_exit();
                        }
                    } else {
                        state.initial_cursor = Some(current);
                    }
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATEAPP => {
            if wparam.0 == 0 {
                let mut state = user_data.state.borrow_mut();
                if !state.is_preview && state.start_instant.elapsed() > Duration::from_millis(400) {
                    state.request_exit();
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let mut state = user_data.state.borrow_mut();
            let is_preview = state.is_preview;
            state.renderer.detach_window(hwnd);
            if is_preview {
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_ID);
                    PostQuitMessage(0);
                }
            }
            LRESULT(0)
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam.0 & 0xFFF0) as u32;
            if cmd == SC_SCREENSAVE || cmd == SC_CLOSE {
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCDESTROY => unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_move_threshold_matches_expected_distance() {
        assert!(!should_exit_on_mouse_move((500, 500), (525, 525), 25));
        assert!(should_exit_on_mouse_move((500, 500), (526, 500), 25));
        assert!(should_exit_on_mouse_move((500, 500), (500, 474), 25));
    }
}
