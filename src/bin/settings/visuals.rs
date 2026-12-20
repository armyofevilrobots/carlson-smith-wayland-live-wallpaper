//! Build the egui visual style from a theme's **full** registry palette
//! (surface, containers, primary, outline, error/warning — not just the fg/bg
//! pair the wallpaper pattern uses), so every theme stays legible.

use carlson_wallpaper::settings::theme::PaletteColors;
use eframe::egui::{Color32, CornerRadius, Stroke, Visuals};

/// `0x00RRGGBB` (lib palette) -> egui color.
fn color32(c: u32) -> Color32 {
    Color32::from_rgb(
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    )
}

fn luminance(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array();
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    let [ar, ag, ab, _] = a.to_array();
    let [br, bg_, bb, _] = b.to_array();
    Color32::from_rgb(mix(ar, br), mix(ag, bg_), mix(ab, bb))
}

pub fn visuals_for(p: &PaletteColors) -> Visuals {
    let surface = color32(p.surface);
    let text = color32(p.text);
    let background = color32(p.background);
    let background_text = color32(p.background_text);
    let rest = color32(p.widget_rest);
    let hovered = color32(p.widget_hover);
    let active = color32(p.widget_active);
    let field = color32(p.field);
    let primary = color32(p.primary);
    let outline = color32(p.outline);
    let warning = color32(p.warning);
    let error = color32(p.error);

    let mut v = if luminance(surface) < 0.5 {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    // Panels and menus sit on the theme's `surface`; `background` shows through
    // in subtle fills so both roles of the theme are used.
    v.window_fill = surface;
    v.panel_fill = surface;
    v.faint_bg_color = mix(surface, background, 0.4);
    v.extreme_bg_color = field;

    v.override_text_color = Some(text);
    v.hyperlink_color = primary;
    v.warn_fg_color = warning;
    v.error_fg_color = error;

    let border = mix(outline, surface, 0.35);
    v.widgets.noninteractive.bg_fill = surface;
    v.widgets.noninteractive.weak_bg_fill = surface;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);

    v.widgets.inactive.bg_fill = rest;
    v.widgets.inactive.weak_bg_fill = rest;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, mix(outline, surface, 0.55));

    v.widgets.hovered.bg_fill = hovered;
    v.widgets.hovered.weak_bg_fill = hovered;
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, text);
    v.widgets.hovered.bg_stroke = Stroke::new(1.5, mix(outline, text, 0.4));

    v.widgets.active.bg_fill = active;
    v.widgets.active.weak_bg_fill = active;
    v.widgets.active.fg_stroke = Stroke::new(1.5, text);
    v.widgets.active.bg_stroke = Stroke::new(1.5, primary);

    v.widgets.open.bg_fill = rest;
    v.widgets.open.weak_bg_fill = rest;
    v.widgets.open.fg_stroke = Stroke::new(1.0, text);
    v.widgets.open.bg_stroke = Stroke::new(1.0, mix(outline, surface, 0.55));

    v.selection.bg_fill = primary.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, primary);

    v.window_stroke = Stroke::new(1.0, border);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);

    // Menu/popup text: the theme pairs `backgroundText` with `background`, and
    // egui menus use the window fill (surface) — keep whichever contrasts.
    if contrast(background_text, surface) < contrast(text, surface) {
        // keep `text`
    } else {
        v.override_text_color = Some(background_text);
    }

    v
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let [r, g, b, _] = c.to_array();
        (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
    };
    (lum(a) - lum(b)).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use carlson_wallpaper::settings::theme::resolve_palette;
    //use carlson_wallpaper::settings::theme::theme_name;
    //use carlson_wallpaper::settings::theme::ThemeArg;

    /// Every theme's palette must build without panicking.
    #[test]
    fn visuals_build_for_all_palettes() {
        for &(name, _) in carlson_wallpaper::settings::theme_palette::REGISTRY_PALETTES {
            let _ = visuals_for(&resolve_palette(Some(name)));
        }
        let _ = visuals_for(&resolve_palette(None));
    }

    /// Legibility: on dark themes the text must be light, on light themes dark.
    #[test]
    fn text_contrasts_with_surface_for_all_themes() {
        for &(name, _) in carlson_wallpaper::settings::theme_palette::REGISTRY_PALETTES {
            let p = resolve_palette(Some(name));
            let v = visuals_for(&p);
            let override_color = v.override_text_color.expect("override text color");
            let lum = |c: Color32| {
                let [r, g, b, _] = c.to_array();
                (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
            };
            assert!(
                (lum(override_color) - lum(color32(p.surface))).abs() > 0.18,
                "{name}: override text {:?} too close to surface {:06x}",
                override_color,
                p.surface
            );
        }
    }
}
