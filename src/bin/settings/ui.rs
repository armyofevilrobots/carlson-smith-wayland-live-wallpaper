//! The Settings window UI, drawn inside the eframe root viewport.

use carlson_wallpaper::settings::{
    Mapping, Settings, CARLSON_MOTIF_GROUPS, CARLSON_MOTIF_NAMES, MAX_ANIMATION_RATE,
    MAX_SINUSOIDAL_CYCLE, MIN_SINUSOIDAL_CYCLE,
};
use carlson_wallpaper::truchet::config::{
    MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_SCALE, MAX_SINUSOIDAL_AMPLITUDE,
    MIN_PERLIN_AMPLITUDE, MIN_PERLIN_OCTAVES, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE,
};
use eframe::egui;

/// Build the settings UI inside the root viewport's `ui`.
/// Returns (settings_changed, close_requested).
pub fn show(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    theme_names: &[String],
    tiles: &[egui::TextureHandle],
) -> (bool, bool) {
    let mut changed = false;
    let mut close = false;

    egui::Panel::top("settings_header").show(ui, |ui| {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.heading("Settings");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(2.0);
    });

    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(open) = heading_accordion(ui, "Appearance", accordion_open(settings, "appearance", true), |ui| {

                // Theme ---------------------------------------------------------
                // While following DMS/Dux the selector is disabled, but still shows
                // the theme currently in use.
                ui.horizontal(|ui| {
                    ui.label("Theme");
                    ui.add_enabled_ui(!settings.follow_dux_theme, |ui| {
                        let current = settings.theme.clone().unwrap_or_else(|| "(default)".into());
                        let mut selected = current.clone();
                        egui::ComboBox::from_id_salt("theme_combo")
                            .selected_text(current.clone())
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for name in theme_names {
                                    ui.selectable_value(&mut selected, name.clone(), name);
                                }
                            });
                        if selected != current {
                            settings.theme = Some(selected);
                            settings.fg = None;
                            settings.bg = None;
                            changed = true;
                        }
                    });
                });
                if ui
                    .checkbox(&mut settings.follow_dux_theme, "Follow DMS/Dux theme")
                    .on_hover_text("Use the theme currently set in DMS (~/.config/dms/settings.json)")
                    .changed()
                {
                    changed = true;
                }

                // Mapping ------------------------------------------------------
                ui.horizontal(|ui| {
                    ui.label("Mapping");
                    let mut sel = settings.mapping;
                    egui::ComboBox::from_id_salt("mapping_combo")
                        .selected_text(match sel {
                            Mapping::Linear => "Linear",
                            Mapping::Hyperbolic => "Hyperbolic",
                            Mapping::Gravity => "Gravity",
                            Mapping::Sinusoidal => "Sinusoidal",
                            Mapping::SinusoidalAngle => "Sinusoidal-angle",
                            Mapping::PerlinDisplacement => "Perlin-displacement",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sel, Mapping::Linear, "Linear");
                            ui.selectable_value(&mut sel, Mapping::Hyperbolic, "Hyperbolic");
                            ui.selectable_value(&mut sel, Mapping::Gravity, "Gravity");
                            ui.selectable_value(&mut sel, Mapping::Sinusoidal, "Sinusoidal");
                            ui.selectable_value(
                                &mut sel,
                                Mapping::SinusoidalAngle,
                                "Sinusoidal-angle",
                            );
                            ui.selectable_value(
                                &mut sel,
                                Mapping::PerlinDisplacement,
                                "Perlin-displacement",
                            );
                        });
                    if sel != settings.mapping {
                        settings.mapping = sel;
                        changed = true;
                    }
                });

                // Gravity well parameters -------------------------------------
                if settings.mapping == Mapping::Gravity {
                    if ui
                        .add(
                            egui::Slider::new(&mut settings.gravity_radius, 0.02..=1.0)
                                .text("Well radius"),
                        )
                        .on_hover_text("Throat radius as a fraction of the shorter screen side")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut settings.gravity_depth, 0.0..=20.0)
                                .text("Depth"),
                        )
                        .on_hover_text("How steep the well wall gets (slope multiplier at the throat)")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut settings.gravity_swirl, -std::f64::consts::PI..=std::f64::consts::PI)
                                .text("Swirl"),
                        )
                        .on_hover_text("Orbital winding at the well centre, in radians")
                        .changed()
                    {
                        changed = true;
                    }
                }

                // Sinusoidal mapping parameters ---------------------------------
                let sinusoidal = matches!(
                    settings.mapping,
                    Mapping::Sinusoidal | Mapping::SinusoidalAngle
                );
                if sinusoidal {
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut settings.sinusoidal_amplitude,
                                MIN_SINUSOIDAL_AMPLITUDE..=MAX_SINUSOIDAL_AMPLITUDE,
                            )
                            .text("Amplitude"),
                        )
                        .on_hover_text("Amplitude of the coordinate scaling (-0.25 to 0.25): 1 + amplitude * sin(distance in tiles * scale)")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut settings.sinusoidal_scale, 0.0..=10.0)
                                .text("Scale (k)"),
                        )
                        .on_hover_text("Angular scale in radians per largest tile")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut settings.sinusoidal_cycle,
                                MIN_SINUSOIDAL_CYCLE..=MAX_SINUSOIDAL_CYCLE,
                            )
                            .text("Cycle (Hz)"),
                        )
                        .on_hover_text(
                            "Cycles of 2π per second at the screen centre (positive = waves outward, negative = inward, 0 = static)",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                }
                if settings.mapping == Mapping::SinusoidalAngle {
                    if ui
                        .add(
                            egui::Slider::new(&mut settings.sinusoidal_angle, 0.0..=360.0)
                                .text("Angle")
                                .suffix("°"),
                        )
                        .on_hover_text("Direction of the 1-D distance: 0° = X axis, 90° = Y axis")
                        .changed()
                    {
                        changed = true;
                    }
                }

                // Perlin displacement parameters ------------------------------
                if settings.mapping == Mapping::PerlinDisplacement {
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut settings.perlin_octaves,
                                MIN_PERLIN_OCTAVES..=MAX_PERLIN_OCTAVES,
                            )
                            .text("Octaves"),
                        )
                        .on_hover_text("Number of octaves of Perlin noise used for the displacement")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut settings.perlin_amplitude,
                                MIN_PERLIN_AMPLITUDE..=MAX_PERLIN_AMPLITUDE,
                            )
                            .text("Amplitude"),
                        )
                        .on_hover_text("How much displacement is added, in largest-tile widths")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut settings.perlin_scale,
                                MIN_PERLIN_SCALE..=MAX_PERLIN_SCALE,
                            )
                            .text("Scale"),
                        )
                        .on_hover_text("Prescale of the position before sampling the noise (noise cells per tile)")
                        .changed()
                    {
                        changed = true;
                    }
                }

                // Foreground / background colors --------------------------------
                let (fg, bg) = settings
                    .resolve_colors()
                    .unwrap_or((0xFF000000, 0xFF22304F));
                ui.horizontal(|ui| {
                    ui.label("Foreground");
                    let mut c = [(fg >> 16) as u8, (fg >> 8) as u8, fg as u8];
                    if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut c).changed() {
                        settings.fg = Some(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                        changed = true;
                    }
                    ui.label("Background");
                    let mut b = [(bg >> 16) as u8, (bg >> 8) as u8, bg as u8];
                    if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut b).changed() {
                        settings.bg = Some(format!("#{:02x}{:02x}{:02x}", b[0], b[1], b[2]));
                        changed = true;
                    }
                });

                // Subdivision strategy -----------------------------------------
                ui.horizontal(|ui| {
                    ui.label("Subdivision strategy");
                    let options = [
                        "none",
                        "left",
                        "right",
                        "radius",
                        "radius-inv",
                        "symmetric-in",
                        "symmetric-out",
                    ];
                    let mut sel = settings.subdivision_strategy.clone();
                    egui::ComboBox::from_id_salt("subdivision_strategy_combo")
                        .selected_text(sel.clone())
                        .show_ui(ui, |ui| {
                            for o in options {
                                ui.selectable_value(&mut sel, o.to_string(), o);
                            }
                        });
                    if sel != settings.subdivision_strategy {
                        settings.subdivision_strategy = sel;
                        changed = true;
                    }
                });

                // Probability / tile size / passes ------------------------------
                if ui
                    .add(egui::Slider::new(&mut settings.probability, 0.0..=1.0).text("Probability"))
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .add(egui::Slider::new(&mut settings.tile_size, 16..=512).text("Tile size"))
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .add(egui::Slider::new(&mut settings.passes, 0..=6).text("Subdivision passes"))
                    .changed()
                {
                    changed = true;
                }

            }) {
                settings.accordions.insert("appearance".to_string(), open);
                changed = true;
            }
            ui.separator();
            if let Some(open) = heading_accordion(ui, "Entropy", accordion_open(settings, "entropy", true), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Rotation rate");
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.rotation_rate)
                                .range(0..=MAX_ANIMATION_RATE),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    let mut sel = settings.rotation_type.clone();
                    egui::ComboBox::from_id_salt("rot_type")
                        .selected_text(sel.clone())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sel, "batch".into(), "batch");
                            ui.selectable_value(&mut sel, "continuous".into(), "continuous");
                        });
                    if sel != settings.rotation_type {
                        settings.rotation_type = sel;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Resorption rate");
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.resorption_rate)
                                .range(0..=MAX_ANIMATION_RATE),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    let mut sel = settings.resorption_type.clone();
                    egui::ComboBox::from_id_salt("res_type")
                        .selected_text(sel.clone())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sel, "batch".into(), "batch");
                            ui.selectable_value(&mut sel, "continuous".into(), "continuous");
                        });
                    if sel != settings.resorption_type {
                        settings.resorption_type = sel;
                        changed = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Mutation rate");
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.mutation_rate)
                                .range(0..=MAX_ANIMATION_RATE),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    let mut sel = settings.mutation_type.clone();
                    egui::ComboBox::from_id_salt("mut_type")
                        .selected_text(sel.clone())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sel, "batch".into(), "batch");
                            ui.selectable_value(&mut sel, "continuous".into(), "continuous");
                        });
                    if sel != settings.mutation_type {
                        settings.mutation_type = sel;
                        changed = true;
                    }
                });

            }) {
                settings.accordions.insert("entropy".to_string(), open);
                changed = true;
            }
            ui.separator();
            if let Some(open) = heading_accordion(ui, "Exclude motifs", accordion_open(settings, "exclude", false), |ui| {
                ui.label("Click a tile to exclude it (press again to enable).");
                ui.label("Excluded tiles appear pressed:");
                changed |= exclude_grid(ui, settings, tiles);
            }) {
                settings.accordions.insert("exclude".to_string(), open);
                changed = true;
            }
            ui.separator();
            if let Some(open) = heading_accordion(ui, "Advanced", accordion_open(settings, "advanced", false), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Callback retry delay");
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.retry_callback_delay)
                                .range(0.1..=600.0)
                                .speed(0.5)
                                .suffix(" s"),
                        )
                        .on_hover_text("Retry a stalled frame callback after this long (max once per delay)")
                        .changed()
                    {
                        changed = true;
                    }
                });
                if ui
                    .checkbox(&mut settings.debug_tiles, "Debug tile borders")
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut settings.show_settings_on_bg_click,
                        "Show settings on super-shift-click on background",
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut settings.show_taskbar_icon, "Settings Taskbar icon")
                    .changed()
                {
                    changed = true;
                }
            }) {
                settings.accordions.insert("advanced".to_string(), open);
                changed = true;
            }

            ui.add_space(8.0);
            if ui.button("Reset to defaults").clicked() {
                let gui = settings.gui.clone();
                *settings = Settings::default();
                settings.gui = gui;
                changed = true;
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    });

    (changed, close)
}

/// A collapsing section whose label is as large as the section headings.
/// `open` is the saved state; returns `Some(new_open)` when the user toggles it.
fn heading_accordion(
    ui: &mut egui::Ui,
    title: &str,
    open: bool,
    body: impl FnOnce(&mut egui::Ui),
) -> Option<bool> {
    let heading_font = ui.style().text_styles[&egui::TextStyle::Heading].clone();
    let resp = ui.scope(|ui| {
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, heading_font);
        egui::CollapsingHeader::new(title)
            .default_open(open)
            .show(ui, body)
    });
    resp.inner
        .header_response
        .clicked()
        .then(|| !open)
}

/// Saved open state of an accordion, falling back to `default`.
fn accordion_open(settings: &Settings, key: &str, default: bool) -> bool {
    settings.accordions.get(key).copied().unwrap_or(default)
}

/// The exclusion thumbnails, one row per tile family (frowns, T-junctions,
/// slash/backslash, bars, then the rest). Returns true if an exclusion changed.
fn exclude_grid(ui: &mut egui::Ui, settings: &mut Settings, tiles: &[egui::TextureHandle]) -> bool {
    let mut changed = false;
    for group in CARLSON_MOTIF_GROUPS {
        ui.horizontal(|ui| {
            for &i in group {
                let name = CARLSON_MOTIF_NAMES[i];
                let excluded = settings.exclude.iter().any(|e| e == name);
                let button = match tiles.get(i) {
                    Some(tex) => egui::Button::image(
                        egui::Image::new(tex).fit_to_exact_size(egui::vec2(40.0, 40.0)),
                    ),
                    // Fallback if thumbnails are unavailable.
                    None => egui::Button::new(name),
                }
                .selected(excluded);
                let resp = ui.add(button).on_hover_text(name);
                if resp.clicked() {
                    if excluded {
                        settings.exclude.retain(|e| e != name);
                    } else {
                        settings.exclude.push(name.to_string());
                    }
                    changed = true;
                }
            }
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use carlson_wallpaper::settings::Settings;

    /// The exclusion thumbnails must be laid out one tile family per row:
    /// four frowns, four T-junctions, slash/backslash, bar pairs, the
    /// remaining three, then the blank tile.
    #[test]
    fn exclusion_tiles_are_grouped_by_family_rows() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        let mut row_counts: Vec<usize> = Vec::new();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 700.0),
                )),
                ..Default::default()
            };
            ctx.begin_pass(raw);
            let mut root = egui::Ui::new(
                ctx.clone(),
                egui::Id::unique("root"),
                egui::UiBuilder::new(),
            );
            let _ = exclude_grid(&mut root, &mut settings, &[]);
            let mut out = ctx.end_pass();
            // No renderer here to apply font/texture uploads.
            out.textures_delta.clear();

            // Count button frames per distinct y coordinate.
            let mut rows: std::collections::BTreeMap<i64, usize> = Default::default();
            for shape in &out.shapes {
                if let egui::Shape::Rect(r) = &shape.shape {
                    if r.rect.width() > 10.0 && r.rect.height() > 10.0 {
                        *rows.entry(r.rect.min.y.round() as i64).or_default() += 1;
                    }
                }
            }
            row_counts = rows.values().copied().collect();
        }
        assert_eq!(row_counts, vec![4, 4, 2, 2, 3, 1], "one row per tile family");
    }
}
