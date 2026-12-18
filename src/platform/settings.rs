use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetSysColorBrush, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    COLOR_BTNFACE, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, BST_CHECKED, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, ShellExecuteW, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsDialogMessageW, IsWindow,
    LoadCursorW, MessageBoxW, PostQuitMessage, RegisterClassExW, SendMessageW, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
    BN_CLICKED, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CREATESTRUCTW, ES_AUTOHSCROLL,
    ES_NUMBER, GWLP_USERDATA, HMENU, IDCANCEL, IDC_ARROW, IDOK, MB_ICONERROR, MB_OK, MSG,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOMOVE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNORMAL,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_NCCREATE,
    WM_NCDESTROY, WM_SETFONT, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::core::config::OffDeskConfig;
use crate::platform::history::{
    compact_and_regenerate_with_options, ensure_desktop_report_shortcut,
    remove_desktop_report_shortcut,
};
use crate::platform::renderer::create_renderer;
use crate::platform::time::windows_screensaver_timeout_secs;
use crate::platform::window::{enable_dpi_awareness, load_app_icon, run_fullscreen};

const SETTINGS_CLASS: PCWSTR = w!("OffDeskSettingsWindowClass");

const ID_SAVE: usize = IDOK.0 as usize;
const ID_CANCEL: usize = IDCANCEL.0 as usize;
const ID_PREVIEW: usize = 101;
const ID_RESET: usize = 102;
const ID_BROWSE_REPORT: usize = 103;
const ID_OPEN_REPORT: usize = 104;
const ID_EDIT_OFFSET: usize = 201;
const ID_EDIT_BADGE: usize = 202;
const ID_EDIT_DRIFT_INTERVAL: usize = 203;
const ID_EDIT_MOUSE_THRESHOLD: usize = 204;
const ID_EDIT_REPORT_DIR: usize = 205;
const ID_CHK_AUTO_OFFSET: usize = 300;
const ID_CHK_SECONDS: usize = 301;
const ID_CHK_PERSIAN: usize = 302;
const ID_CHK_GREGORIAN: usize = 304;
const ID_CHK_DRIFT: usize = 305;
const ID_CHK_MOUSE_CLICK: usize = 306;
const ID_CHK_MOUSE_MOVE: usize = 307;
const ID_CHK_CURRENT_TIME: usize = 308;
const ID_CHK_PERSIAN_REPORT: usize = 309;
const ID_CHK_DESKTOP_SHORTCUT: usize = 310;

struct SettingsControls {
    font: HFONT,
    edit_offset: HWND,
    edit_badge: HWND,
    edit_drift_interval: HWND,
    edit_mouse_threshold: HWND,
    edit_report_dir: HWND,
    chk_auto_offset: HWND,
    chk_seconds: HWND,
    chk_current_time: HWND,
    chk_gregorian: HWND,
    chk_persian: HWND,
    chk_persian_report: HWND,
    chk_desktop_shortcut: HWND,
    chk_drift: HWND,
    chk_mouse_click: HWND,
    chk_mouse_move: HWND,
}

struct DialogContext {
    hinstance: HINSTANCE,
    initial_config: OffDeskConfig,
    controls: Option<SettingsControls>,
}

/// Shows the native DPI-aware English Settings window for `/c` mode.
pub fn show_settings_dialog(parent_hwnd: Option<isize>) -> windows::core::Result<()> {
    enable_dpi_awareness();
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    register_settings_class(hinstance)?;

    let valid_parent = parent_hwnd
        .map(|h| HWND(h as *mut c_void))
        .filter(|&hwnd| unsafe { IsWindow(Some(hwnd)).as_bool() });

    if let Some(parent) = valid_parent {
        unsafe {
            let _ = EnableWindow(parent, false);
        }
    }

    let (win_w, win_h) = (490, 628);
    let (x, y) = compute_centered_origin(valid_parent, win_w, win_h);

    let ctx = Box::into_raw(Box::new(DialogContext {
        hinstance,
        initial_config: OffDeskConfig::load_default(),
        controls: None,
    }));

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            SETTINGS_CLASS,
            w!("OffDesk Screensaver Settings"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            win_w,
            win_h,
            valid_parent,
            None,
            Some(hinstance),
            Some(ctx as *const c_void),
        )?
    };

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if let Some(parent) = valid_parent {
        unsafe {
            let _ = EnableWindow(parent, true);
            let _ = SetFocus(Some(parent));
        }
    }

    Ok(())
}

fn register_settings_class(hinstance: HINSTANCE) -> windows::core::Result<()> {
    let icon = load_app_icon(hinstance);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinstance,
        hIcon: icon,
        hIconSm: icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        hbrBackground: unsafe { GetSysColorBrush(COLOR_BTNFACE) },
        lpszClassName: SETTINGS_CLASS,
        ..Default::default()
    };

    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
        return Err(windows::core::Error::from_thread());
    }
    Ok(())
}

fn compute_centered_origin(parent: Option<HWND>, width: i32, height: i32) -> (i32, i32) {
    if let Some(p) = parent {
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(p, &mut rc).is_ok() } {
            let cx = (rc.left + rc.right) / 2;
            let cy = (rc.top + rc.bottom) / 2;
            return ((cx - width / 2).max(0), (cy - height / 2).max(0));
        }
    }
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    (((sw - width) / 2).max(0), ((sh - height) / 2).max(0))
}

fn scale_px(base: i32, dpi: u32) -> i32 {
    ((base as f32) * (dpi as f32 / 96.0)).round() as i32
}

fn displayed_report_dir(cfg: &OffDeskConfig) -> String {
    cfg.resolved_report_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn build_controls(hwnd: HWND, hinstance: HINSTANCE, cfg: &OffDeskConfig) -> SettingsControls {
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let s = |v: i32| scale_px(v, dpi);

    let font = unsafe {
        CreateFontW(
            -s(14),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Segoe UI"),
        )
    };

    let auto_label_text = match windows_screensaver_timeout_secs() {
        Some(secs) if secs % 60 == 0 => {
            format!(
                "Sync start offset with Windows idle timeout (current: {} min)",
                secs / 60
            )
        }
        Some(secs) => {
            format!("Sync start offset with Windows idle timeout (current: {secs} sec)")
        }
        None => "Sync start offset with Windows idle timeout (inactive in Windows)".to_string(),
    };
    let auto_label_wide = HSTRING::from(auto_label_text);
    let chk_auto_offset = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_AUTO_OFFSET,
        PCWSTR(auto_label_wide.as_ptr()),
        s(24),
        s(20),
        s(426),
        s(24),
        cfg.auto_windows_idle_offset,
    );

    let edit_offset = create_labeled_edit(
        hwnd,
        hinstance,
        font,
        ID_EDIT_OFFSET,
        w!("Manual start offset (minutes):"),
        &cfg.start_offset_minutes.to_string(),
        s(24),
        s(52),
        s(270),
        s(140),
        s(24),
        true,
    );

    let edit_badge = create_labeled_edit(
        hwnd,
        hinstance,
        font,
        ID_EDIT_BADGE,
        w!("Top badge label:"),
        &cfg.badge_text,
        s(24),
        s(86),
        s(230),
        s(180),
        s(24),
        false,
    );

    let chk_seconds = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_SECONDS,
        w!("Show seconds on timer and clock (HH:MM:SS)"),
        s(24),
        s(126),
        s(416),
        s(24),
        cfg.show_seconds,
    );
    let chk_current_time = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_CURRENT_TIME,
        w!("Show live wall clock"),
        s(24),
        s(154),
        s(416),
        s(24),
        cfg.show_current_time,
    );
    let chk_gregorian = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_GREGORIAN,
        w!("Show date (e.g., November 27, 2026)"),
        s(24),
        s(182),
        s(416),
        s(24),
        cfg.show_gregorian_date,
    );
    let chk_persian = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_PERSIAN,
        w!("Show Persian (Jalali) date on screensaver"),
        s(24),
        s(210),
        s(416),
        s(24),
        cfg.show_persian_date,
    );
    let chk_persian_report = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_PERSIAN_REPORT,
        w!("Use Persian language && Jalali calendar in HTML report"),
        s(24),
        s(238),
        s(426),
        s(24),
        cfg.persian_report,
    );
    let chk_drift = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_DRIFT,
        w!("OLED/IPS burn-in protection (smooth pixel drift)"),
        s(24),
        s(272),
        s(416),
        s(24),
        cfg.drift_enabled,
    );

    let edit_drift_interval = create_labeled_edit(
        hwnd,
        hinstance,
        font,
        ID_EDIT_DRIFT_INTERVAL,
        w!("Drift interval (5-3600 sec):"),
        &cfg.drift_interval_secs.to_string(),
        s(44),
        s(302),
        s(250),
        s(140),
        s(24),
        true,
    );

    let chk_mouse_click = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_MOUSE_CLICK,
        w!("Dismiss on mouse click (keyboard always dismisses)"),
        s(24),
        s(342),
        s(426),
        s(24),
        cfg.exit_on_mouse_click,
    );
    let chk_mouse_move = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_MOUSE_MOVE,
        w!("Dismiss on mouse movement"),
        s(24),
        s(370),
        s(416),
        s(24),
        cfg.exit_on_mouse_move,
    );

    let edit_mouse_threshold = create_labeled_edit(
        hwnd,
        hinstance,
        font,
        ID_EDIT_MOUSE_THRESHOLD,
        w!("Mouse movement threshold (1-500 px):"),
        &cfg.mouse_exit_threshold_px.to_string(),
        s(44),
        s(400),
        s(250),
        s(140),
        s(24),
        true,
    );

    // HTML Report Save Folder section
    let report_label = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("HTML report folder (default: Documents\\OffDesk Reports):"),
            WS_CHILD | WS_VISIBLE,
            s(24),
            s(438),
            s(420),
            s(20),
            Some(hwnd),
            None,
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(report_label, font);

    let report_path_str = displayed_report_dir(cfg);
    let report_path_wide = HSTRING::from(report_path_str.as_str());
    let edit_report_dir = unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            &report_path_wide,
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | (ES_AUTOHSCROLL as u32)),
            s(24),
            s(460),
            s(332),
            s(24),
            Some(hwnd),
            Some(HMENU(ID_EDIT_REPORT_DIR as *mut c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(edit_report_dir, font);

    create_button(
        hwnd,
        hinstance,
        font,
        ID_BROWSE_REPORT,
        w!("Browse..."),
        s(364),
        s(459),
        s(80),
        s(26),
        false,
    );

    let chk_desktop_shortcut = create_checkbox(
        hwnd,
        hinstance,
        font,
        ID_CHK_DESKTOP_SHORTCUT,
        w!("Create \"OffDesk Report\" shortcut on Desktop"),
        s(24),
        s(492),
        s(426),
        s(24),
        cfg.desktop_report_shortcut,
    );

    let btn_y = s(532);
    let btn_h = s(30);
    create_button(
        hwnd,
        hinstance,
        font,
        ID_PREVIEW,
        w!("Preview"),
        s(24),
        btn_y,
        s(76),
        btn_h,
        false,
    );
    create_button(
        hwnd,
        hinstance,
        font,
        ID_OPEN_REPORT,
        w!("Open Report"),
        s(106),
        btn_y,
        s(98),
        btn_h,
        false,
    );
    create_button(
        hwnd,
        hinstance,
        font,
        ID_RESET,
        w!("Reset"),
        s(210),
        btn_y,
        s(68),
        btn_h,
        false,
    );
    create_button(
        hwnd,
        hinstance,
        font,
        ID_SAVE,
        w!("Save"),
        s(286),
        btn_y,
        s(76),
        btn_h,
        true,
    );
    create_button(
        hwnd,
        hinstance,
        font,
        ID_CANCEL,
        w!("Cancel"),
        s(368),
        btn_y,
        s(76),
        btn_h,
        false,
    );

    // Resize dialog cleanly for high-DPI monitors
    let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, s(486), s(618), SWP_NOMOVE | SWP_NOZORDER) };

    let controls = SettingsControls {
        font,
        edit_offset,
        edit_badge,
        edit_drift_interval,
        edit_mouse_threshold,
        edit_report_dir,
        chk_auto_offset,
        chk_seconds,
        chk_current_time,
        chk_gregorian,
        chk_persian,
        chk_persian_report,
        chk_desktop_shortcut,
        chk_drift,
        chk_mouse_click,
        chk_mouse_move,
    };
    sync_dependent_states(&controls);
    controls
}

#[allow(clippy::too_many_arguments)]
fn create_labeled_edit(
    parent: HWND,
    hinstance: HINSTANCE,
    font: HFONT,
    id: usize,
    label: PCWSTR,
    value: &str,
    x: i32,
    y: i32,
    label_w: i32,
    edit_w: i32,
    h: i32,
    numeric: bool,
) -> HWND {
    let static_ctrl = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            label,
            WS_CHILD | WS_VISIBLE,
            x,
            y + 3,
            label_w,
            h,
            Some(parent),
            None,
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(static_ctrl, font);

    let edit_style = WINDOW_STYLE(
        WS_CHILD.0
            | WS_VISIBLE.0
            | WS_TABSTOP.0
            | (ES_AUTOHSCROLL as u32)
            | if numeric { ES_NUMBER as u32 } else { 0 },
    );
    let value_wide = HSTRING::from(value);
    let edit_x = x + label_w + 10;
    let edit = unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            &value_wide,
            edit_style,
            edit_x,
            y,
            edit_w,
            h,
            Some(parent),
            Some(HMENU(id as *mut c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(edit, font);
    edit
}

#[allow(clippy::too_many_arguments)]
fn create_checkbox(
    parent: HWND,
    hinstance: HINSTANCE,
    font: HFONT,
    id: usize,
    text: PCWSTR,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    checked: bool,
) -> HWND {
    let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | (BS_AUTOCHECKBOX as u32));
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            text,
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as *mut c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(hwnd, font);
    set_checkbox(hwnd, checked);
    hwnd
}

#[allow(clippy::too_many_arguments)]
fn create_button(
    parent: HWND,
    hinstance: HINSTANCE,
    font: HFONT,
    id: usize,
    text: PCWSTR,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_default: bool,
) -> HWND {
    let btn_type = if is_default {
        BS_DEFPUSHBUTTON
    } else {
        BS_PUSHBUTTON
    };
    let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | (btn_type as u32));
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            text,
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as *mut c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    apply_font(hwnd, font);
    hwnd
}

fn apply_font(hwnd: HWND, font: HFONT) {
    if !hwnd.is_invalid() && !font.is_invalid() {
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
}

fn set_checkbox(hwnd: HWND, checked: bool) {
    let state = if checked { BST_CHECKED.0 as usize } else { 0 };
    unsafe {
        let _ = SendMessageW(hwnd, BM_SETCHECK, Some(WPARAM(state)), None);
    }
}

fn is_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, None, None).0 == BST_CHECKED.0 as isize }
}

fn read_text(hwnd: HWND) -> String {
    let mut buf = [0_u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn pick_folder_dialog(owner: HWND) -> Option<String> {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let should_uninit = hr.is_ok();

    let picked = (|| -> Option<String> {
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()? };
        let opts = unsafe { dialog.GetOptions().ok()? };
        unsafe {
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            let _ = dialog.SetTitle(w!("Select folder to save OffDesk HTML reports"));
            dialog.Show(Some(owner)).ok()?;
        }
        let item = unsafe { dialog.GetResult().ok()? };
        let pwstr = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok()? };
        let path_opt = unsafe { pwstr.to_string().ok() };
        unsafe {
            CoTaskMemFree(Some(pwstr.0.cast()));
        }
        path_opt
    })();

    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }
    picked
}

fn open_report_for_controls(owner: HWND, controls: &SettingsControls) {
    let cfg = read_config_from_controls(controls);
    let Some(dir): Option<PathBuf> = cfg.resolved_report_dir() else {
        unsafe {
            let _ = MessageBoxW(
                Some(owner),
                w!("Could not determine report folder path."),
                w!("OffDesk Screensaver"),
                MB_OK | MB_ICONERROR,
            );
        }
        return;
    };

    match compact_and_regenerate_with_options(&dir, cfg.persian_report, cfg.desktop_report_shortcut) {
        Ok(report_path) => {
            let wide_path = HSTRING::from(report_path.as_os_str());
            let res = unsafe {
                ShellExecuteW(
                    Some(owner),
                    w!("open"),
                    &wide_path,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if (res.0 as isize) <= 32 {
                unsafe {
                    let _ = MessageBoxW(
                        Some(owner),
                        w!("Report was generated, but could not be opened in the default browser."),
                        w!("OffDesk Screensaver"),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
        }
        Err(_) => unsafe {
            let _ = MessageBoxW(
                Some(owner),
                w!("Could not write report to the selected folder.\nPlease pick a writable folder (such as Documents\\OffDesk Reports)."),
                w!("OffDesk Screensaver"),
                MB_OK | MB_ICONERROR,
            );
        },
    }
}

fn sync_dependent_states(controls: &SettingsControls) {
    unsafe {
        let _ = EnableWindow(controls.edit_offset, !is_checked(controls.chk_auto_offset));
        let _ = EnableWindow(controls.edit_drift_interval, is_checked(controls.chk_drift));
        let _ = EnableWindow(
            controls.edit_mouse_threshold,
            is_checked(controls.chk_mouse_move),
        );
    }
}

fn apply_config_to_controls(controls: &SettingsControls, cfg: &OffDeskConfig) {
    let report_path = displayed_report_dir(cfg);
    unsafe {
        let _ = SetWindowTextW(
            controls.edit_offset,
            &HSTRING::from(cfg.start_offset_minutes.to_string()),
        );
        let _ = SetWindowTextW(controls.edit_badge, &HSTRING::from(cfg.badge_text.as_str()));
        let _ = SetWindowTextW(
            controls.edit_drift_interval,
            &HSTRING::from(cfg.drift_interval_secs.to_string()),
        );
        let _ = SetWindowTextW(
            controls.edit_mouse_threshold,
            &HSTRING::from(cfg.mouse_exit_threshold_px.to_string()),
        );
        let _ = SetWindowTextW(
            controls.edit_report_dir,
            &HSTRING::from(report_path.as_str()),
        );
    }
    set_checkbox(controls.chk_auto_offset, cfg.auto_windows_idle_offset);
    set_checkbox(controls.chk_seconds, cfg.show_seconds);
    set_checkbox(controls.chk_current_time, cfg.show_current_time);
    set_checkbox(controls.chk_gregorian, cfg.show_gregorian_date);
    set_checkbox(controls.chk_persian, cfg.show_persian_date);
    set_checkbox(controls.chk_persian_report, cfg.persian_report);
    set_checkbox(controls.chk_desktop_shortcut, cfg.desktop_report_shortcut);
    set_checkbox(controls.chk_drift, cfg.drift_enabled);
    set_checkbox(controls.chk_mouse_click, cfg.exit_on_mouse_click);
    set_checkbox(controls.chk_mouse_move, cfg.exit_on_mouse_move);
    sync_dependent_states(controls);
}

fn read_config_from_controls(controls: &SettingsControls) -> OffDeskConfig {
    let defaults = OffDeskConfig::default();
    let offset = read_text(controls.edit_offset)
        .trim()
        .parse::<u32>()
        .unwrap_or(defaults.start_offset_minutes)
        .min(100_000);
    let badge_raw = read_text(controls.edit_badge).trim().to_string();
    let badge_text = if badge_raw.is_empty() {
        defaults.badge_text
    } else {
        badge_raw.chars().take(40).collect()
    };
    let drift_interval_secs = read_text(controls.edit_drift_interval)
        .trim()
        .parse::<u32>()
        .unwrap_or(defaults.drift_interval_secs)
        .clamp(5, 3600);
    let mouse_exit_threshold_px = read_text(controls.edit_mouse_threshold)
        .trim()
        .parse::<i32>()
        .unwrap_or(defaults.mouse_exit_threshold_px)
        .clamp(1, 500);

    let raw_report_dir = read_text(controls.edit_report_dir).trim().to_string();
    let default_dir_str = OffDeskConfig::default_report_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let report_dir = if raw_report_dir.is_empty()
        || (!default_dir_str.is_empty() && raw_report_dir.eq_ignore_ascii_case(&default_dir_str))
    {
        String::new()
    } else {
        raw_report_dir.chars().take(260).collect()
    };

    OffDeskConfig {
        auto_windows_idle_offset: is_checked(controls.chk_auto_offset),
        start_offset_minutes: offset,
        drift_enabled: is_checked(controls.chk_drift),
        drift_interval_secs,
        show_persian_date: is_checked(controls.chk_persian),
        show_gregorian_date: is_checked(controls.chk_gregorian),
        show_seconds: is_checked(controls.chk_seconds),
        show_current_time: is_checked(controls.chk_current_time),
        persian_digits: defaults.persian_digits,
        badge_text,
        exit_on_mouse_move: is_checked(controls.chk_mouse_move),
        exit_on_mouse_click: is_checked(controls.chk_mouse_click),
        mouse_exit_threshold_px,
        persian_report: is_checked(controls.chk_persian_report),
        desktop_report_shortcut: is_checked(controls.chk_desktop_shortcut),
        report_dir,
    }
}

unsafe extern "system" fn settings_wnd_proc(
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

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut DialogContext;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let ctx = unsafe { &mut *ptr };

    match msg {
        WM_CREATE => {
            ctx.controls = Some(build_controls(hwnd, ctx.hinstance, &ctx.initial_config));
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = wparam.0 & 0xFFFF;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if notify == BN_CLICKED {
                match cmd_id {
                    ID_CHK_AUTO_OFFSET | ID_CHK_DRIFT | ID_CHK_MOUSE_MOVE => {
                        if let Some(controls) = &ctx.controls {
                            sync_dependent_states(controls);
                        }
                    }
                    ID_BROWSE_REPORT => {
                        if let Some(controls) = &ctx.controls {
                            if let Some(folder) = pick_folder_dialog(hwnd) {
                                unsafe {
                                    let _ = SetWindowTextW(
                                        controls.edit_report_dir,
                                        &HSTRING::from(folder.as_str()),
                                    );
                                }
                            }
                        }
                    }
                    ID_OPEN_REPORT => {
                        if let Some(controls) = &ctx.controls {
                            open_report_for_controls(hwnd, controls);
                        }
                    }
                    ID_SAVE => {
                        if let Some(controls) = &ctx.controls {
                            let new_cfg = read_config_from_controls(controls);
                            let save_result = OffDeskConfig::default_path()
                                .ok_or_else(|| {
                                    std::io::Error::new(
                                        std::io::ErrorKind::NotFound,
                                        "APPDATA path unavailable",
                                    )
                                })
                                .and_then(|path| new_cfg.save_to_path(&path));
                            if save_result.is_err() {
                                unsafe {
                                    let _ = MessageBoxW(
                                        Some(hwnd),
                                        w!("Failed to save configuration file."),
                                        w!("OffDesk Screensaver"),
                                        MB_OK | MB_ICONERROR,
                                    );
                                }
                                return LRESULT(0);
                            }
                            if new_cfg.desktop_report_shortcut {
                                if let Some(dir) = new_cfg.resolved_report_dir() {
                                    let report_path = dir.join("report.html");
                                    if report_path.exists() {
                                        let _ = ensure_desktop_report_shortcut(&report_path);
                                    } else {
                                        let _ = compact_and_regenerate_with_options(
                                            &dir,
                                            new_cfg.persian_report,
                                            true,
                                        );
                                    }
                                }
                            } else {
                                remove_desktop_report_shortcut();
                            }
                        }
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                    ID_CANCEL => unsafe {
                        let _ = DestroyWindow(hwnd);
                    },
                    ID_RESET => {
                        if let Some(controls) = &ctx.controls {
                            apply_config_to_controls(controls, &OffDeskConfig::default());
                        }
                    }
                    ID_PREVIEW => {
                        if let Some(controls) = &ctx.controls {
                            let preview_cfg = read_config_from_controls(controls);
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                            let _ = run_fullscreen(preview_cfg, create_renderer(), false);
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_SHOW);
                            }
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(controls) = ctx.controls.take() {
                if !controls.font.is_invalid() {
                    unsafe {
                        let _ = DeleteObject(controls.font.into());
                    }
                }
            }
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            DefWindowProcW(hwnd, msg, wparam, lparam)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}