//! Derive an egui visual style from the active wallpaper theme so the Settings
//! window matches the background's foreground/background colors.

use carlson_wallpaper::settings::theme::ThemeArg;
use eframe::egui::{Color32, CornerRadius, Stroke, Visuals};

/// truchet colors are `0xAARRGGBB`; egui wants straight RGBA.
fn color32(c: u32) -> Color32 {
    Color32::from_rgb(((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8)
}

fn luminance(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array();
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

/// Lighten (amt > 0) or darken (amt < 0) a color by a fraction of its distance
/// to white/black.
fn shift(c: Color32, amt: f32) -> Color32 {
    let [r, g, b, a] = c.to_array();
    let f = |v: u8| {
        let v = v as f32;
        let out = if amt >= 0.0 { v + (255.0 - v) * amt } else { v * (1.0 + amt) };
        out.clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(f(r), f(g), f(b), a)
}

/// Resolve the theme's ink/background colors, falling back to the defaults.
pub fn theme_colors(theme: Option<&str>) -> (u32, u32) {
    let (default_fg, default_bg) = match theme.and_then(|t| {
        <ThemeArg as clap::ValueEnum>::from_str(t, true).ok()
    }) {
        Some(t) => t.colors(),
        None => ("black", "navy"),
    };
    // Theme colors are always valid hex/named colors.
    let fg = carlson_wallpaper::settings::parse_color(default_fg).unwrap_or(0xFF00_0000);
    let bg = carlson_wallpaper::settings::parse_color(default_bg).unwrap_or(0xFF_22_30_4F);
    (fg, bg)
}

pub fn visuals_for(fg: u32, bg: u32) -> Visuals {
    let fg = color32(fg);
    let bg = color32(bg);
    let dark = luminance(bg) < 0.5;

    let mut v = if dark { Visuals::dark() } else { Visuals::light() };

    // Surface colors come straight from the theme.
    v.window_fill = bg;
    v.panel_fill = bg;
    v.faint_bg_color = shift(bg, if dark { 0.04 } else { -0.04 });
    v.extreme_bg_color = shift(bg, if dark { -0.25 } else { 0.35 });

    v.override_text_color = Some(fg);
    v.hyperlink_color = fg;
    v.warn_fg_color = if dark { Color32::from_rgb(255, 200, 90) } else { Color32::from_rgb(160, 110, 0) };
    v.error_fg_color = if dark { Color32::from_rgb(255, 120, 120) } else { Color32::from_rgb(180, 40, 40) };

    // Widget fills: a slightly raised/lowered variant of the theme background.
    let inactive = shift(bg, if dark { 0.08 } else { -0.08 });
    let hovered = shift(bg, if dark { 0.16 } else { -0.16 });
    let active = shift(bg, if dark { 0.24 } else { -0.24 });
    let stroke = Stroke::new(1.0, shift(fg, if dark { -0.2 } else { 0.2 }));

    v.widgets.noninteractive.bg_fill = bg;
    v.widgets.noninteractive.weak_bg_fill = bg;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, fg);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, shift(bg, if dark { 0.12 } else { -0.12 }));

    v.widgets.inactive.bg_fill = inactive;
    v.widgets.inactive.weak_bg_fill = inactive;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, fg);
    v.widgets.inactive.bg_stroke = stroke;

    v.widgets.hovered.bg_fill = hovered;
    v.widgets.hovered.weak_bg_fill = hovered;
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, fg);
    v.widgets.hovered.bg_stroke = Stroke::new(1.5, fg);

    v.widgets.active.bg_fill = active;
    v.widgets.active.weak_bg_fill = active;
    v.widgets.active.fg_stroke = Stroke::new(1.5, fg);
    v.widgets.active.bg_stroke = Stroke::new(1.5, fg);

    v.widgets.open.bg_fill = inactive;
    v.widgets.open.weak_bg_fill = inactive;
    v.widgets.open.fg_stroke = Stroke::new(1.0, fg);
    v.widgets.open.bg_stroke = stroke;

    v.selection.bg_fill = fg.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, fg);

    v.window_stroke = Stroke::new(1.0, shift(bg, if dark { 0.18 } else { -0.18 }));
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);

    v
}
