#![windows_subsystem = "windows"]

use offdesk::core::args::{parse_args, ScreensaverMode};
use offdesk::core::config::{log_line, OffDeskConfig};
use offdesk::platform::renderer::create_renderer;
use offdesk::platform::settings::show_settings_dialog;
use offdesk::platform::window::{run_fullscreen, run_preview};

fn main() {
    std::panic::set_hook(Box::new(|info| log_line(&format!("PANIC: {info}"))));

    let mode = parse_args(std::env::args().skip(1));
    let config = OffDeskConfig::load_default();

    let result = match mode {
        ScreensaverMode::Show => run_fullscreen(config, create_renderer(), true),
        ScreensaverMode::Preview { parent_hwnd } => {
            run_preview(parent_hwnd, config, create_renderer())
        }
        ScreensaverMode::Configure { parent_hwnd } => show_settings_dialog(parent_hwnd),
    };

    if let Err(err) = result {
        log_line(&format!("OffDesk failed: {err:?}"));
    }
}