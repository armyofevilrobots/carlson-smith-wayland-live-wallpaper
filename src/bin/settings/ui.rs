//! The Settings window UI, drawn inside the eframe root viewport.

use carlson_wallpaper::settings::{
    Mapping, MappingSpec, Settings, CARLSON_MOTIF_GROUPS, CARLSON_MOTIF_NAMES, MAX_ANIMATION_RATE,
    MAX_MAPPINGS, MAX_SINUSOIDAL_CYCLE, MIN_SINUSOIDAL_CYCLE,
};
use carlson_wallpaper::truchet::config::{
    MAX_HYPERBOLIC_SCALE, MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_RATE,
    MAX_PERLIN_SCALE, MAX_SINUSOIDAL_AMPLITUDE, MAX_SPIN_RATE, MIN_HYPERBOLIC_SCALE,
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
            configure_slider_width(ui);
            let theme_open = accordion_open(settings, "appearance", true);
            let theme_title = if theme_open {
                "Theme".to_string()
            } else {
                format!(
                    "Theme ({})",
                    settings.theme.as_deref().unwrap_or("(default)")
                )
            };
            if let Some(open) = heading_accordion(ui, "appearance", &theme_title, theme_open, |ui| {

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

            }) {
                settings.accordions.insert("appearance".to_string(), open);
                changed = true;
            }
            ui.separator();
            // Subdivision ----------------------------------------------------
            if let Some(open) = heading_accordion(ui, "subdivision", "Subdivision", accordion_open(settings, "subdivision", true), |ui| {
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
                settings.accordions.insert("subdivision".to_string(), open);
                changed = true;
            }

            ui.separator();
            // Mapping ---------------------------------------------------------
            // Each mapping is its own sub-accordion with a drag handle and
            // a trashcan; dragging a handle onto another mapping reorders
            // the chain.
            if let Some(open) = heading_accordion(ui, "mapping", "Mapping", accordion_open(settings, "mapping", true), |ui| {
                let mut delete_index: Option<usize> = None;
                let mut move_from_to: Option<(usize, usize)> = None;
                let mapping_count = settings.mappings.len();
                for index in 0..mapping_count {
                    let can_delete = mapping_count > 1;
                    let title = format!(
                        "{}. {}",
                        index + 1,
                        mapping_display_name(settings.mappings[index].mapping)
                    );
                    let section_id = ui.make_persistent_id(("mapping_section", index));
                    let drag_id = ui.make_persistent_id(("mapping_drag", index));
                    let (_, dropped) = ui.dnd_drop_zone::<usize, _>(
                        // Match the parent panel background: `dnd_drop_zone`
                        // otherwise paints the inactive widget fill when given
                        // an unstyled frame.
                        egui::Frame::NONE.fill(ui.visuals().panel_fill),
                        |ui| {
                            let header =
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ui.ctx(),
                                    section_id,
                                    true,
                                )
                                .show_header(ui, |ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if trash_button(ui, can_delete).clicked() {
                                                delete_index = Some(index);
                                            }
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.dnd_drag_source(drag_id, index, |ui| {
                                                        drag_handle(ui);
                                                    });
                                                    ui.strong(&title);
                                                },
                                            );
                                        },
                                    );
                                });
                            let _ = header.body(|ui| {
                                if mapping_controls(ui, index, &mut settings.mappings[index]) {
                                    changed = true;
                                }
                            });
                        },
                    );
                    if let Some(from) = dropped {
                        move_from_to = Some((*from, index));
                    }
                }
                if let Some((from, to)) = move_from_to {
                    if from != to
                        && from < settings.mappings.len()
                        && to < settings.mappings.len()
                    {
                        let item = settings.mappings.remove(from);
                        settings.mappings.insert(to, item);
                        changed = true;
                    }
                }
                if let Some(index) = delete_index {
                    if settings.mappings.len() > 1 {
                        settings.mappings.remove(index);
                        changed = true;
                    }
                }
                ui.horizontal(|ui| {
                    let can_add = settings.mappings.len() < MAX_MAPPINGS;
                    if ui
                        .add_enabled(can_add, egui::Button::new("Add another mapping"))
                        .on_disabled_hover_text(format!(
                            "At most {MAX_MAPPINGS} mappings are supported"
                        ))
                        .clicked()
                    {
                        settings.mappings.push(MappingSpec::default());
                        changed = true;
                    }
                });
            }) {
                settings.accordions.insert("mapping".to_string(), open);
                changed = true;
            }
            ui.separator();
            if let Some(open) = heading_accordion(ui, "entropy", "Entropy", accordion_open(settings, "entropy", true), |ui| {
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
            if let Some(open) = heading_accordion(ui, "exclude", "Exclude motifs", accordion_open(settings, "exclude", false), |ui| {
                ui.label("Click a tile to exclude it (press again to enable).");
                ui.label("Excluded tiles appear pressed:");
                changed |= exclude_grid(ui, settings, tiles);
            }) {
                settings.accordions.insert("exclude".to_string(), open);
                changed = true;
            }
            ui.separator();
            if let Some(open) = heading_accordion(ui, "advanced", "Advanced", accordion_open(settings, "advanced", false), |ui| {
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

fn mapping_display_name(mapping: Mapping) -> &'static str {
    match mapping {
        Mapping::Linear => "Linear",
        Mapping::Hyperbolic => "Hyperbolic",
        Mapping::Gravity => "Gravity",
        Mapping::Spin => "Spin",
        Mapping::Sinusoidal => "Sinusoidal",
        Mapping::SinusoidalAngle => "Sinusoidal-angle",
        Mapping::PerlinDisplacement => "Perlin-displacement",
    }
}

/// A painted 6-dot drag grip (the surrounding `dnd_drag_source` senses the drag).
fn drag_handle(ui: &mut egui::Ui) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::hover());
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let painter = ui.painter();
    for row in 0..3 {
        for col in 0..2 {
            let x = rect.left() + 4.0 + col as f32 * 5.0;
            let y = rect.top() + 4.0 + row as f32 * 5.0;
            painter.circle_filled(egui::pos2(x, y), 1.4, color);
        }
    }
}

/// A small painted trashcan button.
fn trash_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(20.0, 20.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.bg_fill);
    }
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.5, color);
    let lid_y = rect.top() + 5.0;
    painter.line_segment(
        [
            egui::pos2(rect.left() + 4.0, lid_y),
            egui::pos2(rect.right() - 4.0, lid_y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + 8.0, lid_y - 3.0),
            egui::pos2(rect.right() - 8.0, lid_y - 3.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + 6.0, lid_y),
            egui::pos2(rect.left() + 7.0, rect.bottom() - 4.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.right() - 6.0, lid_y),
            egui::pos2(rect.right() - 7.0, rect.bottom() - 4.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + 7.0, rect.bottom() - 4.0),
            egui::pos2(rect.right() - 7.0, rect.bottom() - 4.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.center().x - 2.0, lid_y + 3.0),
            egui::pos2(rect.center().x - 2.0, rect.bottom() - 7.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.center().x + 2.0, lid_y + 3.0),
            egui::pos2(rect.center().x + 2.0, rect.bottom() - 7.0),
        ],
        stroke,
    );
    if enabled {
        response.on_hover_text("Remove mapping")
    } else {
        response.on_hover_text("At least one mapping is required")
    }
}

/// Controls for one mapping entry in the chain. Returns true if changed.
fn mapping_controls(ui: &mut egui::Ui, index: usize, spec: &mut MappingSpec) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Mapping");
        let mut sel = spec.mapping;
        egui::ComboBox::from_id_salt(("mapping_combo", index))
            .selected_text(mapping_display_name(sel))
            .show_ui(ui, |ui| {
                for m in [
                    Mapping::Linear,
                    Mapping::Hyperbolic,
                    Mapping::Gravity,
                    Mapping::Spin,
                    Mapping::Sinusoidal,
                    Mapping::SinusoidalAngle,
                    Mapping::PerlinDisplacement,
                ] {
                    ui.selectable_value(&mut sel, m, mapping_display_name(m));
                }
            });
        if sel != spec.mapping {
            spec.mapping = sel;
            changed = true;
        }
    });

    // Hyperbolic parameters ------------------------------------------------
    if spec.mapping == Mapping::Hyperbolic {
        if ui
            .add(
                egui::Slider::new(&mut spec.hyperbolic_scale, MIN_HYPERBOLIC_SCALE..=MAX_HYPERBOLIC_SCALE)
                    .step_by(0.05)
                    .text("Pole scale"),
            )
            .on_hover_text(
                "Scales the distance between the two poles (1.0 = default; 2.0 is like a screen twice as wide)",
            )
            .changed()
        {
            changed = true;
        }
    }

    // Gravity parameters --------------------------------------------------
    if spec.mapping == Mapping::Gravity {
        if ui
            .add(egui::Slider::new(&mut spec.gravity_radius, 0.02..=1.0).text("Well radius"))
            .on_hover_text("Throat radius as a fraction of the shorter screen side")
            .changed()
        {
            changed = true;
        }
        if ui
            .add(egui::Slider::new(&mut spec.gravity_depth, 0.0..=20.0).text("Depth"))
            .on_hover_text("How steep the well wall gets (slope multiplier at the throat)")
            .changed()
        {
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(
                    &mut spec.gravity_swirl,
                    -std::f64::consts::PI..=std::f64::consts::PI,
                )
                .text("Swirl"),
            )
            .on_hover_text("Orbital winding at the well centre, in radians")
            .changed()
        {
            changed = true;
        }
    }

    // Spin parameters ------------------------------------------------------
    if spec.mapping == Mapping::Spin {
        if ui
            .add(
                egui::Slider::new(&mut spec.spin_rate, 0.0..=MAX_SPIN_RATE)
                    .step_by(0.005)
                    .text("Spin rate (rev/s)"),
            )
            .on_hover_text("Full rotations of the tile field per second (0.0 to 0.25; 0 = static)")
            .changed()
        {
            changed = true;
        }
    }

    // Sinusoidal parameters ------------------------------------------------
    let sinusoidal = matches!(
        spec.mapping,
        Mapping::Sinusoidal | Mapping::SinusoidalAngle
    );
    if sinusoidal {
        if ui
            .add(
                egui::Slider::new(
                    &mut spec.sinusoidal_amplitude,
                    MIN_SINUSOIDAL_AMPLITUDE..=MAX_SINUSOIDAL_AMPLITUDE,
                )
                .text("Amplitude"),
            )
            .on_hover_text(
                "Amplitude of the coordinate scaling (-0.25 to 0.25): 1 + amplitude * sin(distance in tiles * scale)",
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .add(egui::Slider::new(&mut spec.sinusoidal_scale, 0.0..=10.0).text("Scale (k)"))
            .on_hover_text("Angular scale in radians per largest tile")
            .changed()
        {
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(
                    &mut spec.sinusoidal_cycle,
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
    if spec.mapping == Mapping::SinusoidalAngle {
        if ui
            .add(
                egui::Slider::new(&mut spec.sinusoidal_angle, 0.0..=360.0)
                    .text("Angle")
                    .suffix("°"),
            )
            .on_hover_text("Direction of the 1-D distance: 0° = X axis, 90° = Y axis")
            .changed()
        {
            changed = true;
        }
    }

    // Perlin parameters ----------------------------------------------------
    if spec.mapping == Mapping::PerlinDisplacement {
        if ui
            .add(
                egui::Slider::new(
                    &mut spec.perlin_octaves,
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
                    &mut spec.perlin_amplitude,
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
                egui::Slider::new(&mut spec.perlin_scale, MIN_PERLIN_SCALE..=MAX_PERLIN_SCALE)
                    .text("Scale"),
            )
            .on_hover_text(
                "Prescale of the position before sampling the noise (noise cells per tile)",
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(&mut spec.perlin_rate, 0.0..=MAX_PERLIN_RATE)
                    .step_by(0.01)
                    .text("Rate (noise/s)"),
            )
            .on_hover_text(
                "Moves the sampling plane through the noise's z axis at this rate (0 = static); gives a crawling noise effect",
            )
            .changed()
        {
            changed = true;
        }
    }

    changed
}

/// Give every slider one uniform width that uses the available Settings
/// window width, reserving enough room for the longest label and value box so
/// no label wraps onto the next line.
fn configure_slider_width(ui: &mut egui::Ui) {
    let indent = ui.spacing().indent;
    let spacing = ui.spacing().item_spacing.x;
    // Sliders live at most two indentation levels deep (Mapping accordion ->
    // mapping entry); leave a little margin for the scrollbar.
    let available = (ui.available_width() - 2.0 * indent - 12.0).max(120.0);
    let font = ui.style().text_styles[&egui::TextStyle::Body].clone();
    const LABELS: &[&str] = &[
        "Probability",
        "Tile size",
        "Subdivision passes",
        "Pole scale",
        "Well radius",
        "Depth",
        "Swirl",
        "Spin rate (rev/s)",
        "Amplitude",
        "Scale (k)",
        "Cycle (Hz)",
        "Angle",
        "Octaves",
        "Scale",
        "Rate (noise/s)",
    ];
    let max_label = LABELS
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0f32, f32::max);
    // The numeric value box is at least `interact_size.x`; reserve a bit more
    // for values like "-0.250", plus two item gaps and a safety margin.
    let value_box = ui.spacing().interact_size.x.max(64.0);
    let width = (available - max_label - value_box - 2.0 * spacing - 8.0).max(80.0);
    ui.spacing_mut().slider_width = width;
}

/// A collapsing section whose label is as large as the section headings.
/// `open` is the saved state; returns `Some(new_open)` when the user toggles it.
fn heading_accordion(
    ui: &mut egui::Ui,
    id_salt: &str,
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
            .id_salt(id_salt)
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
