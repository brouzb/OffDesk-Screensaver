/// Represents the standard Windows screensaver execution mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreensaverMode {
    /// `/s`: Run the fullscreen screensaver across monitors.
    Show,
    /// No args (Explorer Configure), `/c`, or `/c:<hwnd>`: Show configuration dialog.
    Configure { parent_hwnd: Option<isize> },
    /// `/p <hwnd>` or `/p:<hwnd>`: Render miniature preview inside Windows Screen Saver Settings.
    Preview { parent_hwnd: Option<isize> },
}

/// Parses Windows screensaver command-line arguments (excluding program name).
///
/// Windows invokes `.scr` binaries with standard patterns:
/// - `/s` or `/S` -> `Show` (also used by Explorer Test / double-click via `scrfile\shell\open`)
/// - `""`, `/c`, `/c:123456`, `/c 123456` -> `Configure` (`""` is used by Explorer Right-click -> Configure)
/// - `/p 123456`, `/p:123456`, `/p` -> `Preview`
///
/// Also supports `-` prefix and case-insensitive flags.
pub fn parse_args<I, S>(args: I) -> ScreensaverMode
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter().map(|s| s.as_ref().trim().to_string());
    let Some(first) = iter.next() else {
        return ScreensaverMode::Configure { parent_hwnd: None };
    };

    if first.is_empty() {
        return ScreensaverMode::Configure { parent_hwnd: None };
    }

    let normalized = first.to_ascii_lowercase();
    let flag = normalized
        .strip_prefix('/')
        .or_else(|| normalized.strip_prefix('-'))
        .unwrap_or(&normalized);

    if let Some(rest) = flag.strip_prefix('c') {
        let hwnd = parse_inline_or_next_hwnd(rest, &mut iter);
        ScreensaverMode::Configure { parent_hwnd: hwnd }
    } else if let Some(rest) = flag.strip_prefix('p') {
        let hwnd = parse_inline_or_next_hwnd(rest, &mut iter);
        ScreensaverMode::Preview { parent_hwnd: hwnd }
    } else {
        ScreensaverMode::Show
    }
}

fn parse_inline_or_next_hwnd(rest: &str, iter: &mut impl Iterator<Item = String>) -> Option<isize> {
    let inline = rest.trim_start_matches(':').trim();
    if !inline.is_empty() {
        return parse_hwnd_value(inline);
    }
    iter.next().and_then(|next| parse_hwnd_value(next.trim()))
}

fn parse_hwnd_value(raw: &str) -> Option<isize> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        isize::from_str_radix(hex, 16).ok()
    } else {
        raw.parse::<isize>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_args_defaults_to_configure() {
        assert_eq!(
            parse_args::<[&str; 0], &str>([]),
            ScreensaverMode::Configure { parent_hwnd: None }
        );
    }

    #[test]
    fn parses_show_variants() {
        assert_eq!(parse_args(["/s"]), ScreensaverMode::Show);
        assert_eq!(parse_args(["/S"]), ScreensaverMode::Show);
        assert_eq!(parse_args(["-s"]), ScreensaverMode::Show);
    }

    #[test]
    fn parses_configure_variants() {
        assert_eq!(
            parse_args(["/c"]),
            ScreensaverMode::Configure { parent_hwnd: None }
        );
        assert_eq!(
            parse_args(["/c:987654"]),
            ScreensaverMode::Configure {
                parent_hwnd: Some(987654)
            }
        );
        assert_eq!(
            parse_args(["/C", "12345"]),
            ScreensaverMode::Configure {
                parent_hwnd: Some(12345)
            }
        );
    }

    #[test]
    fn parses_preview_variants() {
        assert_eq!(
            parse_args(["/p", "65536"]),
            ScreensaverMode::Preview {
                parent_hwnd: Some(65536)
            }
        );
        assert_eq!(
            parse_args(["/P:0x10020"]),
            ScreensaverMode::Preview {
                parent_hwnd: Some(0x10020)
            }
        );
        assert_eq!(
            parse_args(["/p"]),
            ScreensaverMode::Preview { parent_hwnd: None }
        );
    }
}
