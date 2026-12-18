use std::collections::HashMap;
use std::f64::consts::PI;

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1BitmapBrush, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat, IDWriteTextLayout, IDWriteTextLayout1,
    IDWriteTypography, DWRITE_FACTORY_TYPE_ISOLATED, DWRITE_FONT_FEATURE,
    DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::{Matrix3x2, Vector2};

use crate::core::config::log_line;
use crate::core::timing::{circadian_aura_colors, colon_breath_opacity, entrance_ease, DigitSlot};
use crate::platform::window::{GdiBaselineRenderer, RenderFrame, ScreenRenderer};

pub(crate) static VAZIRMATN_BOLD_TTF: &[u8] =
    include_bytes!("../../assets/fonts/Vazirmatn-Bold.ttf");
const EMBEDDED_FONT_FAMILY: &str = "Vazirmatn";

/// Creates the GPU Direct2D renderer, falling back to GDI if Direct2D init fails.
pub fn create_renderer() -> Box<dyn ScreenRenderer> {
    match Direct2DRenderer::new() {
        Ok(d2d) => Box::new(d2d),
        Err(err) => {
            log_line(&format!(
                "Direct2D init failed, falling back to GDI renderer: {err:?}"
            ));
            Box::new(GdiBaselineRenderer)
        }
    }
}

fn rgba(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a: alpha }
}

fn multiply_matrix(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

fn scale_about(scale: f32, cx: f32, cy: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: cx * (1.0 - scale),
        M32: cy * (1.0 - scale),
    }
}

fn translate_matrix(tx: f32, ty: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: 1.0,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0,
        M31: tx,
        M32: ty,
    }
}

struct AmbientGlowCache {
    width_dip: f32,
    height_dip: f32,
    primary_hex: u32,
    secondary_hex: u32,
    primary_brush: ID2D1RadialGradientBrush,
    secondary_brush: ID2D1RadialGradientBrush,
}

/// Device-dependent brushes cached per render target (automatically released on target recreation).
struct TargetBrushes {
    card_bg: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
    pill_border: ID2D1SolidColorBrush,
    badge_text: ID2D1SolidColorBrush,
    watch_aura: ID2D1SolidColorBrush,
    white: ID2D1SolidColorBrush,
    clock_bg: ID2D1SolidColorBrush,
    clock_border: ID2D1SolidColorBrush,
    clock_text: ID2D1SolidColorBrush,
    clock_icon: ID2D1SolidColorBrush,
    date_bg: ID2D1SolidColorBrush,
    weekday: ID2D1SolidColorBrush,
    persian: ID2D1SolidColorBrush,
    divider: ID2D1SolidColorBrush,
    gregorian: ID2D1SolidColorBrush,
    sep: ID2D1SolidColorBrush,
    shadow_layers: [ID2D1SolidColorBrush; 5],
    grain_brush: Option<ID2D1BitmapBrush>,
    ambient_glow: Option<AmbientGlowCache>,
}

impl TargetBrushes {
    fn new(rt: &ID2D1RenderTarget) -> windows::core::Result<Self> {
        let grain_brush = create_frosted_grain_brush(rt);
        unsafe {
            Ok(Self {
                card_bg: rt.CreateSolidColorBrush(&rgba(0x14171D, 0.62), None)?,
                pill_bg: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.11), None)?,
                pill_border: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.10), None)?,
                badge_text: rt.CreateSolidColorBrush(&rgba(0xAEAEB4, 1.0), None)?,
                watch_aura: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.06), None)?,
                white: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 1.0), None)?,
                clock_bg: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.075), None)?,
                clock_border: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.14), None)?,
                clock_text: rt.CreateSolidColorBrush(&rgba(0xF2F2F7, 0.96), None)?,
                clock_icon: rt.CreateSolidColorBrush(&rgba(0x64D2FF, 0.92), None)?,
                date_bg: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.085), None)?,
                weekday: rt.CreateSolidColorBrush(&rgba(0xAEAEB8, 1.0), None)?,
                persian: rt.CreateSolidColorBrush(&rgba(0x38A3FF, 1.0), None)?,
                divider: rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.16), None)?,
                gregorian: rt.CreateSolidColorBrush(&rgba(0xE5E5EA, 1.0), None)?,
                sep: rt.CreateSolidColorBrush(&rgba(0x63636A, 1.0), None)?,
                shadow_layers: [
                    rt.CreateSolidColorBrush(&rgba(0x000000, 0.05), None)?,
                    rt.CreateSolidColorBrush(&rgba(0x000000, 0.08), None)?,
                    rt.CreateSolidColorBrush(&rgba(0x000000, 0.12), None)?,
                    rt.CreateSolidColorBrush(&rgba(0x000000, 0.16), None)?,
                    rt.CreateSolidColorBrush(&rgba(0x000000, 0.20), None)?,
                ],
                grain_brush,
                ambient_glow: None,
            })
        }
    }

    fn ensure_ambient_glow(
        &mut self,
        rt: &ID2D1RenderTarget,
        width_dip: f32,
        height_dip: f32,
        radius: f32,
        primary_hex: u32,
        secondary_hex: u32,
    ) -> windows::core::Result<&AmbientGlowCache> {
        let needs_rebuild = match &self.ambient_glow {
            Some(cached) => {
                (cached.width_dip - width_dip).abs() >= 0.5
                    || (cached.height_dip - height_dip).abs() >= 0.5
                    || cached.primary_hex != primary_hex
                    || cached.secondary_hex != secondary_hex
            }
            None => true,
        };

        if needs_rebuild {
            let primary_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(primary_hex, 0.17),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.40,
                    color: rgba(primary_hex, 0.085),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0x000000, 0.0),
                },
            ];
            let secondary_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(secondary_hex, 0.13),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: rgba(secondary_hex, 0.05),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0x000000, 0.0),
                },
            ];

            let (primary_brush, secondary_brush) = unsafe {
                let p_coll = rt.CreateGradientStopCollection(
                    &primary_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let p_brush = rt.CreateRadialGradientBrush(
                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: Vector2 { X: 0.0, Y: 0.0 },
                        gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                        radiusX: radius,
                        radiusY: radius,
                    },
                    None,
                    &p_coll,
                )?;

                let s_coll = rt.CreateGradientStopCollection(
                    &secondary_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let sec_r = radius * 0.78;
                let s_brush = rt.CreateRadialGradientBrush(
                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: Vector2 { X: 0.0, Y: 0.0 },
                        gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                        radiusX: sec_r,
                        radiusY: sec_r,
                    },
                    None,
                    &s_coll,
                )?;
                (p_brush, s_brush)
            };

            self.ambient_glow = Some(AmbientGlowCache {
                width_dip,
                height_dip,
                primary_hex,
                secondary_hex,
                primary_brush,
                secondary_brush,
            });
        }

        Ok(self
            .ambient_glow
            .as_ref()
            .expect("ambient glow initialized"))
    }
}

/// Builds a subtle 128x128 tileable monochrome micro-grain texture to prevent dark-mode banding.
fn create_frosted_grain_brush(rt: &ID2D1RenderTarget) -> Option<ID2D1BitmapBrush> {
    const SIZE: u32 = 128;
    let mut pixels = vec![0_u8; (SIZE * SIZE * 4) as usize];
    let mut state: u64 = 0xD1B5_4A32_D192_ED03;

    for chunk in pixels.as_chunks_mut::<4>().0 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let alpha = if (state & 0x3) == 0 {
            ((state >> 8) % 6) as u8 // 0..=5 out of 255 (~0..2% subtle frosted speckle)
        } else {
            0
        };
        // Premultiplied BGRA white noise
        chunk[0] = alpha;
        chunk[1] = alpha;
        chunk[2] = alpha;
        chunk[3] = alpha;
    }

    let bmp_props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };

    let bitmap = unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: SIZE,
                height: SIZE,
            },
            Some(pixels.as_ptr().cast()),
            SIZE * 4,
            &bmp_props,
        )
        .ok()?
    };

    let brush_props = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_WRAP,
        extendModeY: D2D1_EXTEND_MODE_WRAP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    };

    unsafe { rt.CreateBitmapBrush(&bitmap, Some(&brush_props), None).ok() }
}

struct WindowTarget {
    rt: ID2D1HwndRenderTarget,
    width_px: u32,
    height_px: u32,
    dpi: u32,
    brushes: Option<TargetBrushes>,
}

struct CachedGlyph {
    layout: IDWriteTextLayout,
    metrics: DWRITE_TEXT_METRICS,
}

struct ScaledFormats {
    scale: f32,
    has_clock: bool,
    badge: IDWriteTextFormat,
    stopwatch: IDWriteTextFormat,
    clock: IDWriteTextFormat,
    weekday: IDWriteTextFormat,
    persian: IDWriteTextFormat,
    gregorian: IDWriteTextFormat,
    dot_sep: IDWriteTextFormat,
    footer_hint: IDWriteTextFormat,
    stopwatch_size: f32,
    clock_size: f32,
    weekday_size: f32,
    persian_size: f32,
    gregorian_size: f32,
    digit_glyphs: Vec<CachedGlyph>,
    colon_glyph: CachedGlyph,
    digit_cell_w: f32,
    colon_cell_w: f32,
    digit_line_h: f32,
}

/// GPU-accelerated Direct2D + DirectWrite renderer recreating the Apple Glass StandBy design.
pub struct Direct2DRenderer {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    in_memory_loader: Option<IDWriteInMemoryFontFileLoader>,
    embedded_font_collection: Option<IDWriteFontCollection>,
    display_font: String,
    ui_font: String,
    persian_font: String,
    tabular_typo: Option<IDWriteTypography>,
    cached_formats: Option<ScaledFormats>,
    targets: HashMap<isize, WindowTarget>,
}

impl Drop for Direct2DRenderer {
    fn drop(&mut self) {
        self.cached_formats = None;
        self.targets.clear();
        self.embedded_font_collection = None;
        if let Some(loader) = self.in_memory_loader.take() {
            unsafe {
                let _ = self.dwrite_factory.UnregisterFontFileLoader(&loader);
            }
        }
    }
}

impl Direct2DRenderer {
    pub fn new() -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)? };

        let (in_memory_loader, embedded_font_collection) =
            match load_embedded_vazirmatn(&dwrite_factory) {
                Some((loader, coll)) => (Some(loader), Some(coll)),
                None => (None, None),
            };

        let (display_font, ui_font, persian_font) = if embedded_font_collection.is_some() {
            (
                EMBEDDED_FONT_FAMILY.to_string(),
                EMBEDDED_FONT_FAMILY.to_string(),
                EMBEDDED_FONT_FAMILY.to_string(),
            )
        } else {
            let mut font_collection: Option<IDWriteFontCollection> = None;
            unsafe {
                let _ = dwrite_factory.GetSystemFontCollection(&mut font_collection, false);
            }
            (
                pick_available_font(
                    font_collection.as_ref(),
                    &[
                        "Segoe UI Variable Display",
                        "Aptos Display",
                        "SF Pro Display",
                        "Segoe UI",
                    ],
                )
                .to_string(),
                pick_available_font(
                    font_collection.as_ref(),
                    &["Segoe UI Variable Text", "Aptos", "SF Pro Text", "Segoe UI"],
                )
                .to_string(),
                pick_available_font(
                    font_collection.as_ref(),
                    &["Vazirmatn", "IRANSansX", "Segoe UI", "Tahoma"],
                )
                .to_string(),
            )
        };

        let tabular_typo = unsafe {
            dwrite_factory.CreateTypography().ok().and_then(|typo| {
                let feature = DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                };
                typo.AddFontFeature(feature).ok().map(|()| typo)
            })
        };

        Ok(Self {
            d2d_factory,
            dwrite_factory,
            in_memory_loader,
            embedded_font_collection,
            display_font,
            ui_font,
            persian_font,
            tabular_typo,
            cached_formats: None,
            targets: HashMap::new(),
        })
    }

    fn ensure_formats(
        &mut self,
        scale: f32,
        has_clock: bool,
    ) -> windows::core::Result<&ScaledFormats> {
        let needs_rebuild = match &self.cached_formats {
            Some(fmt) => (fmt.scale - scale).abs() > 0.005 || fmt.has_clock != has_clock,
            None => true,
        };

        if needs_rebuild {
            let stopwatch_size = ((if has_clock { 166.0 } else { 225.0 }) * scale).max(4.0);
            let clock_size = (152.0 * scale).max(4.0);
            let weekday_size = ((if has_clock { 32.0 } else { 44.0 }) * scale).max(4.0);
            let persian_size = ((if has_clock { 66.0 } else { 92.0 }) * scale).max(4.0);
            let gregorian_size = ((if has_clock { 66.0 } else { 92.0 }) * scale).max(4.0);
            let dot_sep_size = ((if has_clock { 58.0 } else { 82.0 }) * scale).max(4.0);

            let badge = self.create_bold_format(&self.ui_font, 22.0 * scale, w!("en-US"), false)?;
            let stopwatch =
                self.create_bold_format(&self.display_font, stopwatch_size, w!("en-US"), false)?;
            let clock =
                self.create_bold_format(&self.display_font, clock_size, w!("en-US"), false)?;
            let weekday =
                self.create_bold_format(&self.ui_font, weekday_size, w!("en-US"), false)?;
            let persian =
                self.create_bold_format(&self.persian_font, persian_size, w!("en-US"), false)?;
            let gregorian =
                self.create_bold_format(&self.ui_font, gregorian_size, w!("en-US"), false)?;
            let dot_sep =
                self.create_bold_format(&self.ui_font, dot_sep_size, w!("en-US"), false)?;
            let footer_hint = self.create_bold_format(
                &self.ui_font,
                (14.5 * scale).max(4.0),
                w!("en-US"),
                false,
            )?;

            // Pre-build cached single-character glyph layouts for zero-allocation rolling digits
            let mut digit_glyphs = Vec::with_capacity(10);
            let mut max_digit_w = 0.0_f32;
            let mut digit_line_h = 0.0_f32;
            for d in '0'..='9' {
                let s = d.to_string();
                let layout = self.create_layout(&s, &stopwatch, 600.0 * scale)?;
                if let Some(typo) = &self.tabular_typo {
                    unsafe {
                        let _ = layout.SetTypography(
                            typo,
                            DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: 1,
                            },
                        );
                    }
                }
                let metrics = layout_metrics(&layout)?;
                max_digit_w = max_digit_w.max(metrics.widthIncludingTrailingWhitespace);
                digit_line_h = digit_line_h.max(metrics.height);
                digit_glyphs.push(CachedGlyph { layout, metrics });
            }

            let colon_layout = self.create_layout(":", &stopwatch, 400.0 * scale)?;
            let colon_metrics = layout_metrics(&colon_layout)?;
            let colon_cell_w =
                (colon_metrics.widthIncludingTrailingWhitespace * 1.15).max(16.0 * scale);
            let colon_glyph = CachedGlyph {
                layout: colon_layout,
                metrics: colon_metrics,
            };

            self.cached_formats = Some(ScaledFormats {
                scale,
                has_clock,
                badge,
                stopwatch,
                clock,
                weekday,
                persian,
                gregorian,
                dot_sep,
                footer_hint,
                stopwatch_size,
                clock_size,
                weekday_size,
                persian_size,
                gregorian_size,
                digit_glyphs,
                colon_glyph,
                digit_cell_w: max_digit_w.max(12.0 * scale),
                colon_cell_w,
                digit_line_h: digit_line_h.max(12.0 * scale),
            });
        }

        Ok(self.cached_formats.as_ref().expect("formats initialized"))
    }

    fn create_bold_format(
        &self,
        family: &str,
        size: f32,
        locale: PCWSTR,
        rtl: bool,
    ) -> windows::core::Result<IDWriteTextFormat> {
        unsafe {
            let fmt = self.dwrite_factory.CreateTextFormat(
                &HSTRING::from(family),
                self.embedded_font_collection.as_ref(),
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size.max(4.0),
                locale,
            )?;
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if rtl {
                let _ = fmt.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            Ok(fmt)
        }
    }

    fn ensure_target(&mut self, hwnd: HWND) -> windows::core::Result<()> {
        let key = hwnd.0 as isize;
        if self.targets.contains_key(&key) {
            return Ok(());
        }

        let mut rc = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rc)? };
        let width_px = (rc.right - rc.left).max(1) as u32;
        let height_px = (rc.bottom - rc.top).max(1) as u32;
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);

        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi as f32,
            dpiY: dpi as f32,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: width_px,
                height: height_px,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };

        let rt = unsafe {
            self.d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)?
        };

        self.targets.insert(
            key,
            WindowTarget {
                rt,
                width_px,
                height_px,
                dpi,
                brushes: None,
            },
        );
        Ok(())
    }

    fn draw_scene(
        &mut self,
        hwnd_key: isize,
        width_dip: f32,
        height_dip: f32,
        frame: &RenderFrame,
    ) -> windows::core::Result<()> {
        let (rt, mut brushes) = {
            let target = self.targets.get_mut(&hwnd_key).expect("target exists");
            let rt: ID2D1RenderTarget = target.rt.clone().into();
            let brushes = match target.brushes.take() {
                Some(b) => b,
                None => TargetBrushes::new(&rt)?,
            };
            (rt, brushes)
        };

        let res = self.render_to_rt_with_brushes(&rt, width_dip, height_dip, frame, &mut brushes);

        if let Some(target) = self.targets.get_mut(&hwnd_key) {
            target.brushes = Some(brushes);
        }
        res
    }

    #[allow(dead_code)]
    fn render_to_rt(
        &mut self,
        rt: &ID2D1RenderTarget,
        width_dip: f32,
        height_dip: f32,
        frame: &RenderFrame,
    ) -> windows::core::Result<()> {
        let mut brushes = TargetBrushes::new(rt)?;
        self.render_to_rt_with_brushes(rt, width_dip, height_dip, frame, &mut brushes)
    }

    fn render_to_rt_with_brushes(
        &mut self,
        rt: &ID2D1RenderTarget,
        width_dip: f32,
        height_dip: f32,
        frame: &RenderFrame,
        brushes: &mut TargetBrushes,
    ) -> windows::core::Result<()> {
        // Card height is 80% of monitor height; scale keeps proportions sharp across resolutions.
        let card_h = (height_dip * 0.80).max(24.0);
        let font_scale = (card_h / 864.0).min(width_dip / 1440.0).max(0.08);
        let _ = self.ensure_formats(font_scale, frame.current_time.is_some())?;

        // Effect 1: Cinema Fade-In + Subtle Zoom (480ms ease-out)
        let entrance = if frame.is_preview {
            1.0
        } else {
            entrance_ease(frame.elapsed_anim_secs, 0.48)
        };
        let zoom = 0.965 + 0.035 * entrance;
        let base_transform = scale_about(zoom, width_dip * 0.5, height_dip * 0.5);

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&rgba(0x000000, 1.0)));

            let draw_result = (|| -> windows::core::Result<()> {
                if frame.is_primary {
                    let glow_radius = (card_h * 0.68).max(220.0 * font_scale);
                    let (primary_hex, secondary_hex) = circadian_aura_colors(frame.total_away_secs);

                    self.draw_ambient_glow(
                        rt,
                        brushes,
                        width_dip,
                        height_dip,
                        glow_radius,
                        primary_hex,
                        secondary_hex,
                        frame,
                        &base_transform,
                    )?;

                    rt.SetTransform(&base_transform);
                    self.draw_glass_card(
                        rt,
                        brushes,
                        width_dip,
                        height_dip,
                        card_h,
                        font_scale,
                        primary_hex,
                        frame,
                        &base_transform,
                    )?;

                    if entrance < 0.999 {
                        rt.SetTransform(&Matrix3x2::identity());
                        let fade_brush =
                            rt.CreateSolidColorBrush(&rgba(0x000000, 1.0 - entrance), None)?;
                        rt.FillRectangle(
                            &D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: width_dip,
                                bottom: height_dip,
                            },
                            &fade_brush,
                        );
                    }
                }
                Ok(())
            })();

            rt.SetTransform(&Matrix3x2::identity());
            let end_result = rt.EndDraw(None, None);
            end_result?;
            draw_result
        }
    }

    /// Effect 2: Dual-layer circadian ambient aura with gentle Lissajous motion & card parallax.
    #[allow(clippy::too_many_arguments)]
    fn draw_ambient_glow(
        &self,
        rt: &ID2D1RenderTarget,
        brushes: &mut TargetBrushes,
        width_dip: f32,
        height_dip: f32,
        radius: f32,
        primary_hex: u32,
        secondary_hex: u32,
        frame: &RenderFrame,
        base_transform: &Matrix3x2,
    ) -> windows::core::Result<()> {
        let glow = brushes.ensure_ambient_glow(
            rt,
            width_dip,
            height_dip,
            radius,
            primary_hex,
            secondary_hex,
        )?;

        let cx = width_dip * 0.5;
        let cy = height_dip * 0.5;
        let t = frame.elapsed_anim_secs;

        let ox1 = (t * 0.17).sin() as f32 * (radius * 0.13) + frame.drift_x * 0.35;
        let oy1 = (t * 0.13).cos() as f32 * (radius * 0.10) + frame.drift_y * 0.35;

        let ox2 = (t * 0.11 + 2.1).cos() as f32 * (radius * 0.17) - frame.drift_x * 0.22;
        let oy2 = (t * 0.19 + 0.8).sin() as f32 * (radius * 0.13) - frame.drift_y * 0.22;

        let primary_ellipse = D2D1_ELLIPSE {
            point: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: radius,
            radiusY: radius,
        };
        let sec_r = radius * 0.78;
        let secondary_ellipse = D2D1_ELLIPSE {
            point: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: sec_r,
            radiusY: sec_r,
        };

        unsafe {
            let m1 = multiply_matrix(&translate_matrix(cx + ox1, cy + oy1), base_transform);
            rt.SetTransform(&m1);
            rt.FillEllipse(&primary_ellipse, &glow.primary_brush);

            let m2 = multiply_matrix(&translate_matrix(cx + ox2, cy + oy2), base_transform);
            rt.SetTransform(&m2);
            rt.FillEllipse(&secondary_ellipse, &glow.secondary_brush);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glass_card(
        &self,
        rt: &ID2D1RenderTarget,
        brushes: &TargetBrushes,
        width_dip: f32,
        height_dip: f32,
        card_h: f32,
        scale: f32,
        aura_accent_hex: u32,
        frame: &RenderFrame,
        base_transform: &Matrix3x2,
    ) -> windows::core::Result<()> {
        let formats = self
            .cached_formats
            .as_ref()
            .expect("formats prepared before draw_glass_card");

        let max_card_w = (width_dip * 0.90).max(40.0);
        let card_pad_x = 68.0 * scale;
        let date_pad_x = 54.0 * scale;
        let date_pad_y = (if frame.current_time.is_some() { 14.0 } else { 22.0 }) * scale;
        let max_date_inner_w = (max_card_w - card_pad_x * 2.0 - date_pad_x * 2.0).max(24.0);
        let max_watch_w = (max_card_w - card_pad_x * 2.0).max(24.0);

        // 1. Build & measure Bold badge
        let badge_layout = self.create_layout(&frame.badge_text, &formats.badge, 1400.0 * scale)?;
        if let Ok(layout1) = badge_layout.cast::<IDWriteTextLayout1>() {
            let len = frame.badge_text.encode_utf16().count() as u32;
            unsafe {
                let _ = layout1.SetCharacterSpacing(
                    0.0,
                    2.8 * scale,
                    0.0,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: len,
                    },
                );
            }
        }
        let badge_metrics = layout_metrics(&badge_layout)?;

        // Determine stopwatch rendering mode (rolling slots vs fallback full layout)
        let use_rolling = !frame.is_preview
            && !frame.digit_slots.is_empty()
            && frame.digit_slots.iter().all(|slot| {
                (slot.curr.is_ascii_digit() || slot.curr == ':')
                    && (slot.prev.is_ascii_digit() || slot.prev == ':')
            });

        let (watch_natural_w, watch_natural_h, watch_fit_scale, fallback_watch) = if use_rolling {
            let raw_w: f32 = frame
                .digit_slots
                .iter()
                .map(|slot| {
                    if slot.curr == ':' {
                        formats.colon_cell_w
                    } else {
                        formats.digit_cell_w
                    }
                })
                .sum();
            let fit = if raw_w > max_watch_w && raw_w > 0.0 {
                (max_watch_w / raw_w).clamp(0.25, 1.0)
            } else {
                1.0
            };
            (raw_w * fit, formats.digit_line_h * fit, fit, None)
        } else {
            let stopwatch_size = formats.stopwatch_size;
            let layout =
                self.create_layout(&frame.stopwatch_text, &formats.stopwatch, 3000.0 * scale)?;
            if let Some(typo) = &self.tabular_typo {
                let len = frame.stopwatch_text.encode_utf16().count() as u32;
                unsafe {
                    let _ = layout.SetTypography(
                        typo,
                        DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: len,
                        },
                    );
                }
            }
            let metrics =
                fit_layout_width(&layout, &frame.stopwatch_text, stopwatch_size, max_watch_w)?;
            (
                metrics.widthIncludingTrailingWhitespace,
                metrics.height,
                1.0,
                Some((layout, metrics)),
            )
        };

        // 1b. Build & measure live wall-clock capsule (`HH:MM` + live analog clock icon)
        let clock_icon_r = 44.0 * scale;
        let clock_icon_d = clock_icon_r * 2.0;
        let clock_gap = 26.0 * scale;
        let clock_pad_x = 44.0 * scale;
        let clock_render = match &frame.current_time {
            Some((txt, hour, minute)) => {
                let layout = self.create_layout(txt, &formats.clock, 2400.0 * scale)?;
                if let Some(typo) = &self.tabular_typo {
                    let len = txt.encode_utf16().count() as u32;
                    unsafe {
                        let _ = layout.SetTypography(
                            typo,
                            DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: len,
                            },
                        );
                    }
                }
                let max_clock_text_w =
                    (max_watch_w - clock_pad_x * 2.0 - clock_icon_d - clock_gap).max(24.0);
                let metrics =
                    fit_layout_width(&layout, txt, formats.clock_size, max_clock_text_w)?;
                Some((layout, metrics, *hour, *minute))
            }
            None => None,
        };
        let (clock_pill_w, clock_pill_h) = match &clock_render {
            Some((_, cm, _, _)) => (
                clock_icon_d + clock_gap + cm.widthIncludingTrailingWhitespace + clock_pad_x * 2.0,
                (cm.height * 0.78).max(clock_icon_d + 22.0 * scale),
            ),
            None => (0.0, 0.0),
        };

        // 2. Build & measure unified weekday header + 3x-scale Bold date layouts
        let mut weekday_layout = match &frame.weekday_label {
            Some(s) => {
                let layout = self.create_layout(s, &formats.weekday, 2400.0 * scale)?;
                if let Ok(layout1) = layout.cast::<IDWriteTextLayout1>() {
                    let len = s.encode_utf16().count() as u32;
                    unsafe {
                        let _ = layout1.SetCharacterSpacing(
                            0.0,
                            5.0 * scale,
                            0.0,
                            DWRITE_TEXT_RANGE {
                                startPosition: 0,
                                length: len,
                            },
                        );
                    }
                }
                Some((s.as_str(), layout))
            }
            None => None,
        };
        let weekday_metrics = match &mut weekday_layout {
            Some((txt, layout)) => Some(fit_layout_width(
                layout,
                txt,
                formats.weekday_size,
                max_date_inner_w,
            )?),
            None => None,
        };

        let mut persian_layout = match &frame.persian_date {
            Some(s) => Some((
                s.as_str(),
                self.create_layout(s, &formats.persian, 3000.0 * scale)?,
            )),
            None => None,
        };
        let mut gregorian_layout = match &frame.gregorian_date {
            Some(s) => Some((
                s.as_str(),
                self.create_layout(s, &formats.gregorian, 3600.0 * scale)?,
            )),
            None => None,
        };

        let mut persian_metrics = match &persian_layout {
            Some((_, l)) => Some(layout_metrics(l)?),
            None => None,
        };
        let mut gregorian_metrics = match &gregorian_layout {
            Some((_, l)) => Some(layout_metrics(l)?),
            None => None,
        };

        let date_sep_gap = 34.0 * scale;
        let has_both = persian_metrics.is_some() && gregorian_metrics.is_some();
        let dot_sep_layout = if has_both {
            Some(self.create_layout("•", &formats.dot_sep, 200.0 * scale)?)
        } else {
            None
        };
        let dot_sep_metrics = match &dot_sep_layout {
            Some(l) => Some(layout_metrics(l)?),
            None => None,
        };

        let combined_single_w = match (&persian_metrics, &dot_sep_metrics, &gregorian_metrics) {
            (Some(pm), Some(dm), Some(gm)) => {
                pm.widthIncludingTrailingWhitespace
                    + date_sep_gap
                    + dm.widthIncludingTrailingWhitespace
                    + date_sep_gap
                    + gm.widthIncludingTrailingWhitespace
            }
            _ => 0.0,
        };

        let stacked_dates = has_both && combined_single_w > max_date_inner_w;

        if let (Some((txt, layout)), Some(metrics)) = (&mut persian_layout, &mut persian_metrics) {
            *metrics = fit_layout_width(layout, txt, formats.persian_size, max_date_inner_w)?;
        }
        if let (Some((txt, layout)), Some(metrics)) =
            (&mut gregorian_layout, &mut gregorian_metrics)
        {
            *metrics = fit_layout_width(layout, txt, formats.gregorian_size, max_date_inner_w)?;
        }

        // 3. Compute pill dimensions & balanced card proportions
        let dot_diameter = 13.0 * scale;
        let dot_gap = 15.0 * scale;
        let badge_pad_x = 28.0 * scale;
        let badge_pad_y = 12.0 * scale;
        let badge_inner_w = dot_diameter + dot_gap + badge_metrics.widthIncludingTrailingWhitespace;
        let badge_pill_w = badge_inner_w + badge_pad_x * 2.0;
        let badge_pill_h = badge_metrics.height.max(18.0 * scale) + badge_pad_y * 2.0;

        let stacked_gap = 16.0 * scale;
        let (date_row_w, date_row_h) = if stacked_dates {
            let pm = persian_metrics.expect("persian present");
            let gm = gregorian_metrics.expect("gregorian present");
            (
                pm.widthIncludingTrailingWhitespace
                    .max(gm.widthIncludingTrailingWhitespace),
                pm.height + stacked_gap + gm.height,
            )
        } else {
            let w = match (&persian_metrics, &dot_sep_metrics, &gregorian_metrics) {
                (Some(pm), Some(dm), Some(gm)) => {
                    pm.widthIncludingTrailingWhitespace
                        + date_sep_gap
                        + dm.widthIncludingTrailingWhitespace
                        + date_sep_gap
                        + gm.widthIncludingTrailingWhitespace
                }
                (Some(pm), None, None) => pm.widthIncludingTrailingWhitespace,
                (None, None, Some(gm)) => gm.widthIncludingTrailingWhitespace,
                _ => 0.0,
            };
            let h = match (&persian_metrics, &gregorian_metrics) {
                (Some(pm), Some(gm)) => pm.height.max(gm.height),
                (Some(pm), None) => pm.height,
                (None, Some(gm)) => gm.height,
                (None, None) => 0.0,
            };
            (w, h)
        };

        let weekday_gap = 12.0 * scale;
        let (date_inner_w, date_inner_h) = if date_row_h > 0.0 {
            if let Some(wm) = &weekday_metrics {
                (
                    date_row_w.max(wm.widthIncludingTrailingWhitespace),
                    wm.height + weekday_gap + date_row_h,
                )
            } else {
                (date_row_w, date_row_h)
            }
        } else {
            (0.0, 0.0)
        };

        let date_pill_w = if date_inner_w > 0.0 {
            date_inner_w + date_pad_x * 2.0
        } else {
            0.0
        };
        let date_pill_h = if date_inner_h > 0.0 {
            date_inner_h + date_pad_y * 2.0
        } else {
            0.0
        };

        let content_w = badge_pill_w
            .max(watch_natural_w)
            .max(clock_pill_w)
            .max(date_pill_w);
        let card_w = (content_w + card_pad_x * 2.0)
            .max(card_h * 1.36)
            .min(max_card_w);

        let max_dx = ((width_dip - card_w) * 0.40).max(0.0);
        let max_dy = ((height_dip - card_h) * 0.40).max(0.0);
        let center_x = width_dip * 0.5 + frame.drift_x.clamp(-max_dx, max_dx);
        let center_y = height_dip * 0.5 + frame.drift_y.clamp(-max_dy, max_dy);

        let card_rect = D2D_RECT_F {
            left: center_x - card_w * 0.5,
            top: center_y - card_h * 0.5,
            right: center_x + card_w * 0.5,
            bottom: center_y + card_h * 0.5,
        };
        let card_radius = (56.0 * scale).clamp(4.0, card_h * 0.22);

        // 4. Soft drop shadow + frosted glass card + micro-grain texture + sheen + specular rim
        self.draw_soft_shadow(rt, brushes, card_rect, card_radius, scale);

        let card_rrect = D2D1_ROUNDED_RECT {
            rect: card_rect,
            radiusX: card_radius,
            radiusY: card_radius,
        };
        unsafe {
            rt.FillRoundedRectangle(&card_rrect, &brushes.card_bg);

            // Subtle frosted micro-grain texture to eliminate banding on dark displays
            if let Some(grain) = &brushes.grain_brush {
                rt.FillRoundedRectangle(&card_rrect, grain);
            }

            // Subtle frosted top glass highlight sheen
            let sheen_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0xFFFFFF, 0.075),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.46,
                    color: rgba(0xFFFFFF, 0.0),
                },
            ];
            let sheen_coll = rt.CreateGradientStopCollection(
                &sheen_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let sheen_brush = rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 {
                        X: card_rect.left,
                        Y: card_rect.top,
                    },
                    endPoint: Vector2 {
                        X: card_rect.left,
                        Y: card_rect.bottom,
                    },
                },
                None,
                &sheen_coll,
            )?;
            rt.FillRoundedRectangle(&card_rrect, &sheen_brush);

            // Static base glass bevel rim
            let border_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0xFFFFFF, 0.22),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0xFFFFFF, 0.05),
                },
            ];
            let stop_coll = rt.CreateGradientStopCollection(
                &border_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let border_brush = rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 {
                        X: card_rect.left,
                        Y: card_rect.top,
                    },
                    endPoint: Vector2 {
                        X: card_rect.left,
                        Y: card_rect.bottom,
                    },
                },
                None,
                &stop_coll,
            )?;
            rt.DrawRoundedRectangle(&card_rrect, &border_brush, (1.4 * scale).max(0.75), None);

            // Effect 3: Liquid Glass Specular Rim (gliding highlight around the card bevel)
            let rim_angle = (frame.elapsed_anim_secs * (2.0 * PI / 18.0)) as f32;
            let spec_x = center_x + rim_angle.cos() * (card_w * 0.50);
            let spec_y = center_y + rim_angle.sin() * (card_h * 0.50);
            let spec_r = (card_w * 0.36).max(80.0 * scale);
            let spec_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0xFFFFFF, 0.44),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.35,
                    color: rgba(aura_accent_hex, 0.22),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0xFFFFFF, 0.0),
                },
            ];
            let spec_coll = rt.CreateGradientStopCollection(
                &spec_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let spec_brush = rt.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 {
                        X: spec_x,
                        Y: spec_y,
                    },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: spec_r,
                    radiusY: spec_r,
                },
                None,
                &spec_coll,
            )?;
            rt.DrawRoundedRectangle(&card_rrect, &spec_brush, (1.7 * scale).max(0.85), None);
        }

        // Balanced vertical distribution across the 80%-height glass card
        let total_content_h = badge_pill_h + watch_natural_h + clock_pill_h + date_pill_h;
        let remaining_v = (card_h - total_content_h).max(12.0 * scale);
        let (top_pad, gap_badge_watch, gap_watch_clock, gap_clock_date) =
            match (clock_pill_h > 0.0, date_pill_h > 0.0) {
                (true, true) => (
                    remaining_v * 0.20,
                    remaining_v * 0.14,
                    remaining_v * 0.18,
                    remaining_v * 0.24,
                ),
                (true, false) => (remaining_v * 0.26, remaining_v * 0.24, remaining_v * 0.24, 0.0),
                (false, true) => (remaining_v * 0.23, remaining_v * 0.24, 0.0, remaining_v * 0.27),
                (false, false) => (remaining_v * 0.34, remaining_v * 0.32, 0.0, 0.0),
            };

        // 5. Top Dynamic Island pill (`AWAY TIME`)
        let mut cursor_y = card_rect.top + top_pad;
        let badge_rect = D2D_RECT_F {
            left: center_x - badge_pill_w * 0.5,
            top: cursor_y,
            right: center_x + badge_pill_w * 0.5,
            bottom: cursor_y + badge_pill_h,
        };
        let badge_rrect = D2D1_ROUNDED_RECT {
            rect: badge_rect,
            radiusX: badge_pill_h * 0.5,
            radiusY: badge_pill_h * 0.5,
        };
        unsafe {
            rt.FillRoundedRectangle(&badge_rrect, &brushes.pill_bg);
            rt.DrawRoundedRectangle(
                &badge_rrect,
                &brushes.pill_border,
                (1.0 * scale).max(0.5),
                None,
            );

            let dot_cx = badge_rect.left + badge_pad_x + dot_diameter * 0.5;
            let dot_cy = badge_rect.top + badge_pill_h * 0.5;
            let glow_r = 17.0 * scale;

            let glow_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0x30D158, 0.58 * frame.dot_opacity),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0x30D158, 0.0),
                },
            ];
            let glow_coll = rt.CreateGradientStopCollection(
                &glow_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let glow_brush = rt.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 {
                        X: dot_cx,
                        Y: dot_cy,
                    },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: glow_r,
                    radiusY: glow_r,
                },
                None,
                &glow_coll,
            )?;
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: dot_cx,
                        Y: dot_cy,
                    },
                    radiusX: glow_r,
                    radiusY: glow_r,
                },
                &glow_brush,
            );

            let dot_brush = rt.CreateSolidColorBrush(&rgba(0x30D158, frame.dot_opacity), None)?;
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: dot_cx,
                        Y: dot_cy,
                    },
                    radiusX: dot_diameter * 0.5,
                    radiusY: dot_diameter * 0.5,
                },
                &dot_brush,
            );

            let text_x = dot_cx + dot_diameter * 0.5 + dot_gap - badge_metrics.left;
            let text_y = badge_rect.top + (badge_pill_h - badge_metrics.height) * 0.5;
            rt.DrawTextLayout(
                Vector2 {
                    X: text_x,
                    Y: text_y,
                },
                &badge_layout,
                &brushes.badge_text,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }

        // 6. Central StandBy Bold Stopwatch (Effect 4: Rolling Digits + Breathing Colons)
        cursor_y += badge_pill_h + gap_badge_watch;
        if let Some((stopwatch_layout, stopwatch_metrics)) = &fallback_watch {
            let watch_x = center_x - stopwatch_metrics.width * 0.5 - stopwatch_metrics.left;
            let watch_y = cursor_y;
            unsafe {
                let aura_offset = (2.6 * scale).max(0.5);
                for (dx, dy) in [
                    (-aura_offset, 0.0),
                    (aura_offset, 0.0),
                    (0.0, -aura_offset),
                    (0.0, aura_offset),
                ] {
                    rt.DrawTextLayout(
                        Vector2 {
                            X: watch_x + dx,
                            Y: watch_y + dy,
                        },
                        stopwatch_layout,
                        &brushes.watch_aura,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                }
                rt.DrawTextLayout(
                    Vector2 {
                        X: watch_x,
                        Y: watch_y,
                    },
                    stopwatch_layout,
                    &brushes.white,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        } else {
            self.draw_rolling_stopwatch(
                rt,
                brushes,
                formats,
                &frame.digit_slots,
                center_x,
                cursor_y,
                watch_fit_scale,
                scale,
                frame.elapsed_anim_secs,
                base_transform,
            )?;
        }

        cursor_y += watch_natural_h;

        // 6b. Live Wall-Clock Capsule (readable from across the room)
        if let Some((clock_layout, clock_metrics, hour, minute)) = &clock_render {
            cursor_y += gap_watch_clock;
            let clock_rect = D2D_RECT_F {
                left: center_x - clock_pill_w * 0.5,
                top: cursor_y,
                right: center_x + clock_pill_w * 0.5,
                bottom: cursor_y + clock_pill_h,
            };
            let clock_radius = (42.0 * scale).clamp(4.0, clock_pill_h * 0.48);
            let clock_rrect = D2D1_ROUNDED_RECT {
                rect: clock_rect,
                radiusX: clock_radius,
                radiusY: clock_radius,
            };
            let icon_cx = clock_rect.left + clock_pad_x + clock_icon_r;
            let icon_cy = clock_rect.top + clock_pill_h * 0.5;
            let hour_angle = ((f32::from(*hour % 12) + f32::from(*minute % 60) / 60.0) / 12.0)
                * std::f32::consts::TAU
                - std::f32::consts::FRAC_PI_2;
            let min_angle = (f32::from(*minute % 60) / 60.0) * std::f32::consts::TAU
                - std::f32::consts::FRAC_PI_2;

            unsafe {
                rt.FillRoundedRectangle(&clock_rrect, &brushes.clock_bg);
                rt.DrawRoundedRectangle(
                    &clock_rrect,
                    &brushes.clock_border,
                    (1.1 * scale).max(0.5),
                    None,
                );

                // Crisp live vector analog clock icon
                let center_pt = Vector2 {
                    X: icon_cx,
                    Y: icon_cy,
                };
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: center_pt,
                        radiusX: clock_icon_r,
                        radiusY: clock_icon_r,
                    },
                    &brushes.clock_icon,
                    (4.2 * scale).max(1.2),
                    None,
                );
                rt.DrawLine(
                    center_pt,
                    Vector2 {
                        X: icon_cx + hour_angle.cos() * (clock_icon_r * 0.50),
                        Y: icon_cy + hour_angle.sin() * (clock_icon_r * 0.50),
                    },
                    &brushes.clock_text,
                    (4.6 * scale).max(1.2),
                    None,
                );
                rt.DrawLine(
                    center_pt,
                    Vector2 {
                        X: icon_cx + min_angle.cos() * (clock_icon_r * 0.74),
                        Y: icon_cy + min_angle.sin() * (clock_icon_r * 0.74),
                    },
                    &brushes.clock_icon,
                    (3.6 * scale).max(1.0),
                    None,
                );
                let pivot_r = (4.2 * scale).max(1.1);
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: center_pt,
                        radiusX: pivot_r,
                        radiusY: pivot_r,
                    },
                    &brushes.clock_text,
                );

                let text_x = icon_cx + clock_icon_r + clock_gap - clock_metrics.left;
                let text_y = clock_rect.top + (clock_pill_h - clock_metrics.height) * 0.5;
                rt.DrawTextLayout(
                    Vector2 {
                        X: text_x,
                        Y: text_y,
                    },
                    clock_layout,
                    &brushes.clock_text,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
            cursor_y += clock_pill_h;
        }

        // 7. Bottom prominent Bold Date Capsule
        if date_pill_h > 0.0 {
            cursor_y += gap_clock_date;
            let date_rect = D2D_RECT_F {
                left: center_x - date_pill_w * 0.5,
                top: cursor_y,
                right: center_x + date_pill_w * 0.5,
                bottom: cursor_y + date_pill_h,
            };
            let date_radius = (34.0 * scale).clamp(4.0, date_pill_h * 0.45);
            let date_rrect = D2D1_ROUNDED_RECT {
                rect: date_rect,
                radiusX: date_radius,
                radiusY: date_radius,
            };
            unsafe {
                rt.FillRoundedRectangle(&date_rrect, &brushes.date_bg);

                let date_border_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: rgba(0xFFFFFF, 0.18),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: rgba(0xFFFFFF, 0.05),
                    },
                ];
                let date_border_coll = rt.CreateGradientStopCollection(
                    &date_border_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )?;
                let date_border_brush = rt.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 {
                            X: date_rect.left,
                            Y: date_rect.top,
                        },
                        endPoint: Vector2 {
                            X: date_rect.left,
                            Y: date_rect.bottom,
                        },
                    },
                    None,
                    &date_border_coll,
                )?;
                rt.DrawRoundedRectangle(
                    &date_rrect,
                    &date_border_brush,
                    (1.2 * scale).max(0.5),
                    None,
                );

                let mut date_row_top = date_rect.top + date_pad_y;
                if let (Some((_, wl)), Some(wm)) = (&weekday_layout, &weekday_metrics) {
                    let wx = center_x - wm.width * 0.5 - wm.left;
                    rt.DrawTextLayout(
                        Vector2 {
                            X: wx,
                            Y: date_row_top,
                        },
                        wl,
                        &brushes.weekday,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                    date_row_top += wm.height + weekday_gap;
                }

                if stacked_dates {
                    if let (Some((_, pl)), Some(pm), Some((_, gl)), Some(gm)) = (
                        &persian_layout,
                        &persian_metrics,
                        &gregorian_layout,
                        &gregorian_metrics,
                    ) {
                        let py = date_row_top;
                        let px = center_x - pm.width * 0.5 - pm.left;
                        rt.DrawTextLayout(
                            Vector2 { X: px, Y: py },
                            pl,
                            &brushes.persian,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );

                        let line_y = py + pm.height + stacked_gap * 0.5;
                        let half_line_w = (date_pill_w * 0.28).max(20.0 * scale);
                        rt.DrawLine(
                            Vector2 {
                                X: center_x - half_line_w,
                                Y: line_y,
                            },
                            Vector2 {
                                X: center_x + half_line_w,
                                Y: line_y,
                            },
                            &brushes.divider,
                            (1.0 * scale).max(0.5),
                            None,
                        );

                        let gy = py + pm.height + stacked_gap;
                        let gx = center_x - gm.width * 0.5 - gm.left;
                        rt.DrawTextLayout(
                            Vector2 { X: gx, Y: gy },
                            gl,
                            &brushes.gregorian,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                } else {
                    let mut x_pos = center_x - date_row_w * 0.5;
                    if let (Some((_, pl)), Some(pm)) = (&persian_layout, &persian_metrics) {
                        let py = date_row_top + (date_row_h - pm.height) * 0.5;
                        rt.DrawTextLayout(
                            Vector2 {
                                X: x_pos - pm.left,
                                Y: py,
                            },
                            pl,
                            &brushes.persian,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                        x_pos += pm.widthIncludingTrailingWhitespace;
                    }

                    if let (Some(dl), Some(dm)) = (&dot_sep_layout, &dot_sep_metrics) {
                        x_pos += date_sep_gap;
                        let dy = date_row_top + (date_row_h - dm.height) * 0.5;
                        rt.DrawTextLayout(
                            Vector2 {
                                X: x_pos - dm.left,
                                Y: dy,
                            },
                            dl,
                            &brushes.sep,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                        x_pos += dm.widthIncludingTrailingWhitespace + date_sep_gap;
                    }

                    if let (Some((_, gl)), Some(gm)) = (&gregorian_layout, &gregorian_metrics) {
                        let gy = date_row_top + (date_row_h - gm.height) * 0.5;
                        rt.DrawTextLayout(
                            Vector2 {
                                X: x_pos - gm.left,
                                Y: gy,
                            },
                            gl,
                            &brushes.gregorian,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                }
            }
        }

        // 8. Subtle bottom report-folder hint (fullscreen primary monitor only)
        if !frame.is_preview {
            if let Some(hint_text) = &frame.report_hint {
                let rt_size = unsafe { rt.GetSize() };
                let max_hint_w = (rt_size.width - 80.0 * scale).max(40.0);
                if let Ok(hint_layout) =
                    self.create_layout(hint_text, &formats.footer_hint, max_hint_w)
                {
                    if let Ok(hm) = layout_metrics(&hint_layout) {
                        let fade = (frame.elapsed_anim_secs as f32 / 0.85).clamp(0.0, 1.0);
                        let hint_alpha = 0.62 * fade;
                        if let Ok(hint_brush) =
                            unsafe { rt.CreateSolidColorBrush(&rgba(0xC2C2CC, hint_alpha), None) }
                        {
                            let mut saved_transform = Matrix3x2::default();
                            let hint_transform = Matrix3x2 {
                                M11: 1.0,
                                M12: 0.0,
                                M21: 0.0,
                                M22: 1.0,
                                M31: frame.drift_x * 0.18,
                                M32: frame.drift_y * 0.12,
                            };
                            let hx = (rt_size.width - hm.widthIncludingTrailingWhitespace) * 0.5
                                - hm.left;
                            let hy = rt_size.height - hm.height - 26.0 * scale;
                            unsafe {
                                rt.GetTransform(&mut saved_transform);
                                rt.SetTransform(&hint_transform);
                                rt.DrawTextLayout(
                                    Vector2 { X: hx, Y: hy },
                                    &hint_layout,
                                    &hint_brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                                rt.SetTransform(&saved_transform);
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rolling_stopwatch(
        &self,
        rt: &ID2D1RenderTarget,
        brushes: &TargetBrushes,
        formats: &ScaledFormats,
        slots: &[DigitSlot],
        center_x: f32,
        watch_y: f32,
        fit_scale: f32,
        scale: f32,
        elapsed_anim_secs: f64,
        base_transform: &Matrix3x2,
    ) -> windows::core::Result<()> {
        let total_raw_w: f32 = slots
            .iter()
            .map(|slot| {
                if slot.curr == ':' {
                    formats.colon_cell_w
                } else {
                    formats.digit_cell_w
                }
            })
            .sum();
        let line_h = formats.digit_line_h;
        let aura_offset = (2.6 * scale).max(0.5);

        let needs_scale = (fit_scale - 1.0).abs() > 0.002;
        if needs_scale {
            let fit_m = scale_about(fit_scale, center_x, watch_y + (line_h * fit_scale) * 0.5);
            let combined = multiply_matrix(&fit_m, base_transform);
            unsafe {
                rt.SetTransform(&combined);
            }
        }

        let draw_res = (|| -> windows::core::Result<()> {
            let colon_opacity = colon_breath_opacity(elapsed_anim_secs);
            let colon_brush = unsafe { rt.CreateSolidColorBrush(&rgba(0xFFFFFF, colon_opacity), None)? };
            let mut cell_x = center_x - total_raw_w * 0.5;

            for slot in slots {
                if slot.curr == ':' {
                    let g = &formats.colon_glyph;
                    let gx = cell_x + (formats.colon_cell_w - g.metrics.width) * 0.5 - g.metrics.left;
                    let gy = watch_y + (line_h - g.metrics.height) * 0.5;
                    unsafe {
                        rt.DrawTextLayout(
                            Vector2 { X: gx, Y: gy },
                            &g.layout,
                            &colon_brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                    cell_x += formats.colon_cell_w;
                    continue;
                }

                let curr_idx = (slot.curr as u8 - b'0') as usize;
                let curr_g = &formats.digit_glyphs[curr_idx];
                let curr_gx =
                    cell_x + (formats.digit_cell_w - curr_g.metrics.width) * 0.5 - curr_g.metrics.left;

                if slot.progress >= 0.999 || slot.prev == slot.curr || !slot.prev.is_ascii_digit() {
                    unsafe {
                        for (dx, dy) in [
                            (-aura_offset, 0.0),
                            (aura_offset, 0.0),
                            (0.0, -aura_offset),
                            (0.0, aura_offset),
                        ] {
                            rt.DrawTextLayout(
                                Vector2 {
                                    X: curr_gx + dx,
                                    Y: watch_y + dy,
                                },
                                &curr_g.layout,
                                &brushes.watch_aura,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                            );
                        }
                        rt.DrawTextLayout(
                            Vector2 {
                                X: curr_gx,
                                Y: watch_y,
                            },
                            &curr_g.layout,
                            &brushes.white,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                } else {
                    let prev_idx = (slot.prev as u8 - b'0') as usize;
                    let prev_g = &formats.digit_glyphs[prev_idx];
                    let prev_gx = cell_x
                        + (formats.digit_cell_w - prev_g.metrics.width) * 0.5
                        - prev_g.metrics.left;

                    let travel = line_h * 0.62;
                    let p = slot.progress;
                    let prev_y = watch_y - travel * p;
                    let curr_y = watch_y + travel * (1.0 - p);
                    let prev_alpha = (1.0 - p).powf(1.35).clamp(0.0, 1.0);
                    let curr_alpha = p.powf(0.85).clamp(0.0, 1.0);

                    let clip_rect = D2D_RECT_F {
                        left: cell_x - 10.0 * scale,
                        top: watch_y - 4.0 * scale,
                        right: cell_x + formats.digit_cell_w + 10.0 * scale,
                        bottom: watch_y + line_h + 4.0 * scale,
                    };

                    unsafe {
                        rt.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    }
                    let clip_res = (|| -> windows::core::Result<()> {
                        unsafe {
                            if prev_alpha > 0.01 {
                                let prev_brush =
                                    rt.CreateSolidColorBrush(&rgba(0xFFFFFF, prev_alpha), None)?;
                                rt.DrawTextLayout(
                                    Vector2 {
                                        X: prev_gx,
                                        Y: prev_y,
                                    },
                                    &prev_g.layout,
                                    &prev_brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                            }
                            if curr_alpha > 0.01 {
                                let curr_brush =
                                    rt.CreateSolidColorBrush(&rgba(0xFFFFFF, curr_alpha), None)?;
                                rt.DrawTextLayout(
                                    Vector2 {
                                        X: curr_gx,
                                        Y: curr_y,
                                    },
                                    &curr_g.layout,
                                    &curr_brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                            }
                        }
                        Ok(())
                    })();
                    unsafe {
                        rt.PopAxisAlignedClip();
                    }
                    clip_res?;
                }

                cell_x += formats.digit_cell_w;
            }
            Ok(())
        })();

        if needs_scale {
            unsafe {
                rt.SetTransform(base_transform);
            }
        }
        draw_res
    }

    fn draw_soft_shadow(
        &self,
        rt: &ID2D1RenderTarget,
        brushes: &TargetBrushes,
        card: D2D_RECT_F,
        radius: f32,
        scale: f32,
    ) {
        let spreads = [36.0_f32, 26.0, 17.0, 9.0, 4.0];
        let y_shift = 16.0 * scale;
        unsafe {
            for (base_spread, brush) in spreads.iter().zip(brushes.shadow_layers.iter()) {
                let spread = base_spread * scale;
                let rrect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: card.left - spread,
                        top: card.top - spread + y_shift,
                        right: card.right + spread,
                        bottom: card.bottom + spread + y_shift,
                    },
                    radiusX: radius + spread * 0.5,
                    radiusY: radius + spread * 0.5,
                };
                rt.FillRoundedRectangle(&rrect, brush);
            }
        }
    }

    fn create_layout(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
    ) -> windows::core::Result<IDWriteTextLayout> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dwrite_factory
                .CreateTextLayout(&utf16, format, max_width.max(40.0), 1200.0)
        }
    }
}

impl ScreenRenderer for Direct2DRenderer {
    fn attach_window(&mut self, hwnd: HWND, _is_primary: bool) {
        let _ = self.ensure_target(hwnd);
    }

    fn resize(&mut self, hwnd: HWND, width: u32, height: u32, dpi: u32) {
        let key = hwnd.0 as isize;
        if let Some(target) = self.targets.get_mut(&key) {
            target.width_px = width.max(1);
            target.height_px = height.max(1);
            target.dpi = dpi.max(96);
            let size = D2D_SIZE_U {
                width: target.width_px,
                height: target.height_px,
            };
            if let Some(brushes) = &mut target.brushes {
                brushes.ambient_glow = None;
            }
            unsafe {
                target.rt.SetDpi(target.dpi as f32, target.dpi as f32);
                let _ = target.rt.Resize(&size);
            }
        }
    }

    fn paint(&mut self, hwnd: HWND, frame: &RenderFrame) {
        let mut ps = PAINTSTRUCT::default();
        let _hdc = unsafe { BeginPaint(hwnd, &mut ps) };

        let key = hwnd.0 as isize;
        if !self.targets.contains_key(&key) && self.ensure_target(hwnd).is_err() {
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            return;
        }

        let (width_dip, height_dip) = {
            let Some(target) = self.targets.get(&key) else {
                unsafe {
                    let _ = EndPaint(hwnd, &ps);
                }
                return;
            };
            let dpi = target.dpi.max(96) as f32;
            (
                target.width_px as f32 * 96.0 / dpi,
                target.height_px as f32 * 96.0 / dpi,
            )
        };

        let res = self.draw_scene(key, width_dip, height_dip, frame);

        if let Err(err) = res {
            if err.code() == D2DERR_RECREATE_TARGET {
                self.targets.remove(&key);
            }
        }

        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }

    fn detach_window(&mut self, hwnd: HWND) {
        self.targets.remove(&(hwnd.0 as isize));
    }
}

fn fit_layout_width(
    layout: &IDWriteTextLayout,
    text: &str,
    base_size: f32,
    max_inner_w: f32,
) -> windows::core::Result<DWRITE_TEXT_METRICS> {
    let mut metrics = layout_metrics(layout)?;
    if metrics.widthIncludingTrailingWhitespace > max_inner_w && max_inner_w > 0.0 {
        let ratio = (max_inner_w / metrics.widthIncludingTrailingWhitespace).clamp(0.25, 1.0);
        let len = text.encode_utf16().count() as u32;
        unsafe {
            layout.SetFontSize(
                (base_size * ratio).max(4.0),
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: len,
                },
            )?;
        }
        metrics = layout_metrics(layout)?;
    }
    Ok(metrics)
}

fn layout_metrics(layout: &IDWriteTextLayout) -> windows::core::Result<DWRITE_TEXT_METRICS> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    unsafe { layout.GetMetrics(&mut metrics)? };
    Ok(metrics)
}

fn pick_available_font<'a>(
    collection: Option<&IDWriteFontCollection>,
    candidates: &[&'a str],
) -> &'a str {
    let Some(coll) = collection else {
        return candidates.last().copied().unwrap_or("Segoe UI");
    };
    for &name in candidates {
        let wide = HSTRING::from(name);
        let mut index = 0_u32;
        let mut exists = false.into();
        if unsafe { coll.FindFamilyName(PCWSTR(wide.as_ptr()), &mut index, &mut exists) }.is_ok()
            && exists.as_bool()
        {
            return name;
        }
    }
    candidates.last().copied().unwrap_or("Segoe UI")
}

fn load_embedded_vazirmatn(
    dwrite_factory: &IDWriteFactory,
) -> Option<(IDWriteInMemoryFontFileLoader, IDWriteFontCollection)> {
    let factory5: IDWriteFactory5 = dwrite_factory.cast().ok()?;
    let loader = unsafe { factory5.CreateInMemoryFontFileLoader().ok()? };
    unsafe { factory5.RegisterFontFileLoader(&loader).ok()? };

    let font_file = unsafe {
        loader
            .CreateInMemoryFontFileReference(
                dwrite_factory,
                VAZIRMATN_BOLD_TTF.as_ptr().cast(),
                VAZIRMATN_BOLD_TTF.len() as u32,
                None,
            )
            .ok()
    };
    let Some(font_file) = font_file else {
        unsafe {
            let _ = factory5.UnregisterFontFileLoader(&loader);
        }
        return None;
    };

    let result = (|| -> windows::core::Result<IDWriteFontCollection> {
        unsafe {
            let set_builder = factory5.CreateFontSetBuilder()?;
            set_builder.AddFontFile(&font_file)?;
            let font_set = set_builder.CreateFontSet()?;
            let coll1 = factory5.CreateFontCollectionFromFontSet(&font_set)?;
            coll1.cast()
        }
    })();

    match result {
        Ok(coll) => Some((loader, coll)),
        Err(_) => {
            unsafe {
                let _ = factory5.UnregisterFontFileLoader(&loader);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_vazirmatn_bold_in_directwrite() {
        let mut renderer = Direct2DRenderer::new().expect("Direct2D/DirectWrite init");
        assert!(renderer.embedded_font_collection.is_some());
        assert_eq!(renderer.display_font, "Vazirmatn");
        assert_eq!(renderer.persian_font, "Vazirmatn");

        let coll = renderer.embedded_font_collection.as_ref().unwrap();
        let count = unsafe { coll.GetFontFamilyCount() };
        let mut idx = 0_u32;
        let mut exists = windows::core::BOOL(0);
        unsafe {
            coll.FindFamilyName(w!("Vazirmatn"), &mut idx, &mut exists)
                .unwrap()
        };
        assert!(count >= 1);
        assert!(exists.as_bool());

        let fmt = renderer
            .create_bold_format("Vazirmatn", 64.0, w!("fa-IR"), true)
            .unwrap();
        let got_coll = unsafe { fmt.GetFontCollection().unwrap() };
        let mut got_idx = 0_u32;
        let mut got_exists = windows::core::BOOL(0);
        unsafe {
            got_coll
                .FindFamilyName(w!("Vazirmatn"), &mut got_idx, &mut got_exists)
                .unwrap()
        };
        assert!(got_exists.as_bool());

        let _ = renderer.ensure_formats(1.0, true).unwrap();

        use windows::Win32::Graphics::Direct2D::D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
        unsafe {
            let hinst: windows::Win32::Foundation::HINSTANCE =
                GetModuleHandleW(None).unwrap().into();
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("d2d_test"),
                WS_POPUP,
                0,
                0,
                640,
                360,
                None,
                None,
                Some(hinst),
                None,
            )
            .unwrap();

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: 640,
                    height: 360,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let hwnd_rt = renderer
                .d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .unwrap();
            let compat_rt = hwnd_rt
                .CreateCompatibleRenderTarget(
                    None,
                    Some(&D2D_SIZE_U {
                        width: 640,
                        height: 360,
                    }),
                    None,
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                )
                .unwrap();

            // Render both entrance fade-in + active mid-roll digit transition + circadian amber
            let rolling_slots = vec![
                DigitSlot { prev: '0', curr: '0', progress: 1.0 },
                DigitSlot { prev: '1', curr: '1', progress: 1.0 },
                DigitSlot { prev: ':', curr: ':', progress: 1.0 },
                DigitSlot { prev: '0', curr: '0', progress: 1.0 },
                DigitSlot { prev: '4', curr: '5', progress: 0.45 },
                DigitSlot { prev: ':', curr: ':', progress: 1.0 },
                DigitSlot { prev: '5', curr: '0', progress: 0.45 },
                DigitSlot { prev: '9', curr: '0', progress: 0.45 },
            ];
            let frame = RenderFrame {
                is_primary: true,
                is_preview: false,
                dpi: 96,
                stopwatch_text: "01:05:00".to_string(),
                current_time: Some(("17:12".to_string(), 17, 12)),
                report_hint: Some("Activity report: Documents\\OffDesk Reports\\report.html".to_string()),
                badge_text: "AWAY TIME".to_string(),
                weekday_label: Some("SATURDAY".to_string()),
                persian_date: Some("7 AZAR".to_string()),
                gregorian_date: Some("28 November 2026".to_string()),
                dot_opacity: 0.85,
                drift_x: 12.0,
                drift_y: -8.0,
                elapsed_anim_secs: 0.25,
                total_away_secs: 3900.0,
                digit_slots: rolling_slots,
            };
            let rt_base: ID2D1RenderTarget = compat_rt.into();
            renderer
                .render_to_rt(&rt_base, 640.0, 360.0, &frame)
                .unwrap();
            let _ = DestroyWindow(hwnd);
        }
    }
}