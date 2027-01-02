//! The Settings window UI, drawn inside the eframe root viewport.

use carlson_wallpaper::settings::presets::{
    delete_preset, list_preset_names, load_preset, save_preset, validate_preset_name,
};
use carlson_wallpaper::settings::{
    hex_variant_name, parse_hex_motif_variant, parse_square_motif_variant, square_variant_name,
    Mapping, MappingSpec, Settings, Tiling, CARLSON_MOTIF_GROUPS, HEX_MOTIF_GROUPS,
    MAX_ANIMATION_RATE, MAX_MAPPINGS, MAX_SINUSOIDAL_CYCLE, MIN_SINUSOIDAL_CYCLE,
};
use carlson_wallpaper::truchet::config::{
    MAX_HYPERBOLIC_SCALE, MAX_PERLIN_AMPLITUDE, MAX_PERLIN_OCTAVES, MAX_PERLIN_RATE,
    MAX_PERLIN_SCALE, MAX_SINUSOIDAL_AMPLITUDE, MAX_SPIN_RATE, MAX_TRI_MIRROR_RADIUS,
    MAX_ZOOM_AMPLITUDE, MAX_ZOOM_RATE, MIN_HYPERBOLIC_SCALE, MIN_PERLIN_AMPLITUDE,
    MIN_PERLIN_OCTAVES, MIN_PERLIN_SCALE, MIN_SINUSOIDAL_AMPLITUDE, MIN_TRI_MIRROR_RADIUS,
    MIN_ZOOM_AMPLITUDE,
};
use eframe::egui;

/// Thumbnail textures for the Exclude motifs grid: regular and inverted
/// variants for both square and hexagonal motif families.
#[derive(Clone, Copy)]
pub struct MotifTiles<'a> {
    pub square: &'a [egui::TextureHandle],
    pub square_inverse: &'a [egui::TextureHandle],
    pub hex: &'a [egui::TextureHandle],
    pub hex_inverse: &'a [egui::TextureHandle],
}

/// Build the settings UI inside the root viewport's `ui`.
/// Returns (settings_changed, close_requested).
pub fn show(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    theme_names: &[String],
    tiles: MotifTiles<'_>,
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
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            // 16px of padding inside the scrollable content, so the scrollbar
            // stays at the right edge of the panel instead of overlapping the
            // controls (or being pushed away from the edge).
            .content_margin(egui::Margin {
                left: 0,
                right: 16,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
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
            // Tiling ----------------------------------------------------------
            {
                let tiling_open = accordion_open(settings, "tiling", true);
                let tiling_title = if tiling_open {
                    "Tiling".to_string()
                } else {
                    format!("Tiling ({})", settings.tiling.display_name())
                };
                if let Some(open) = heading_accordion(ui, "tiling", &tiling_title, tiling_open, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Tiling");
                        let mut selected = settings.tiling;
                        egui::ComboBox::from_id_salt("tiling_combo")
                            .selected_text(selected.display_name())
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for t in [Tiling::CarlsonSmith, Tiling::HexagonalCarlsonSmith] {
                                    ui.selectable_value(&mut selected, t, t.display_name());
                                }
                            });
                        if selected != settings.tiling {
                            settings.tiling = selected;
                            if selected == Tiling::CarlsonSmith
                                && matches!(
                                    settings.subdivision_strategy.as_str(),
                                    "tri-mirror" | "tri-mirror-radius"
                                )
                            {
                                settings.subdivision_strategy = "symmetric-in".to_string();
                            }
                            changed = true;
                        }
                    });
                }) {
                    settings.accordions.insert("tiling".to_string(), open);
                    changed = true;
                }
            }
            ui.separator();
            // Subdivision ----------------------------------------------------
            if let Some(open) = heading_accordion(ui, "subdivision", "Subdivision", accordion_open(settings, "subdivision", true), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Subdivision strategy");
                    let mut options = vec![
                        "none",
                        "left",
                        "right",
                        "radius",
                        "radius-inv",
                        "symmetric-in",
                        "symmetric-out",
                    ];
                    if settings.tiling == Tiling::HexagonalCarlsonSmith {
                        options.push("tri-mirror");
                        options.push("tri-mirror-radius");
                    }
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
                if settings.subdivision_strategy == "tri-mirror-radius"
                    && ui
                        .add(
                            egui::Slider::new(
                                &mut settings.tri_mirror_radius,
                                MIN_TRI_MIRROR_RADIUS..=MAX_TRI_MIRROR_RADIUS,
                            )
                            .text("Radius"),
                        )
                        .changed()
                {
                    changed = true;
                }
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
                let mut toggle_disabled: Option<usize> = None;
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
                                            if mapping_toggle_button(
                                                ui,
                                                settings.mappings[index].enabled,
                                            )
                                            .clicked()
                                            {
                                                toggle_disabled = Some(index);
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
                if let Some(index) = toggle_disabled {
                    if index < settings.mappings.len() {
                        settings.mappings[index].enabled = !settings.mappings[index].enabled;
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
            if let Some(open) = heading_accordion(ui, "presets", "Presets", accordion_open(settings, "presets", false), |ui| {
                changed |= presets_section(ui, settings);
            }) {
                settings.accordions.insert("presets".to_string(), open);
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
                    .checkbox(&mut settings.outline_hex_tiles, "Outline hex tiles")
                    .on_hover_text("Draw a red outline around every hexagonal tile's notional boundary (hexagonal tiling only)")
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

/// Size of the tiny preset action icons (save/overwrite / delete).
const PRESET_ICON_SIZE: f32 = 14.0;

/// The Presets accordion body: saved preset buttons plus the name input and
/// Save Preset button. Returns true if a preset was applied to `settings`.
fn presets_section(ui: &mut egui::Ui, settings: &mut Settings) -> bool {
    let mut changed = false;
    let input_id = ui.make_persistent_id("csw_preset_name_input");
    let status_id = ui.make_persistent_id("csw_preset_status");
    let pending_delete_id = ui.make_persistent_id("csw_preset_pending_delete");
    let pending_overwrite_id = ui.make_persistent_id("csw_preset_pending_overwrite");
    let mut preset_name: String = ui.ctx().data(|d| d.get_temp(input_id).unwrap_or_default());
    let previous_name = preset_name.clone();
    // `get_temp` is typed: store `Option<T>` and read `Option<T>` (then flatten).
    let mut status: Option<(bool, String)> = ui
        .ctx()
        .data(|d| d.get_temp::<Option<(bool, String)>>(status_id))
        .flatten();
    let mut pending_delete: Option<String> = ui
        .ctx()
        .data(|d| d.get_temp::<Option<String>>(pending_delete_id))
        .flatten();
    let mut pending_overwrite: Option<String> = ui
        .ctx()
        .data(|d| d.get_temp::<Option<String>>(pending_overwrite_id))
        .flatten();
    // Show the confirmation modals on the frame after the icon click.
    let show_delete_modal = pending_delete.is_some();
    let show_overwrite_modal = pending_overwrite.is_some();

    match list_preset_names() {
        Ok(names) if names.is_empty() => {
            ui.label("No saved presets.");
        }
        Ok(names) => {
            ui.horizontal_wrapped(|ui| {
                for name in &names {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if ui.button(name).clicked() {
                            match load_preset(name) {
                                Ok(preset) => {
                                    preset.apply_to(settings);
                                    changed = true;
                                    status = Some((true, format!("Applied preset '{name}'")));
                                }
                                Err(e) => {
                                    status = Some((
                                        false,
                                        format!("Could not load preset '{name}': {e}"),
                                    ));
                                }
                            }
                        }
                        if save_icon_button(
                            ui,
                            PRESET_ICON_SIZE,
                            true,
                            "Overwrite preset with current state",
                        )
                        .clicked()
                        {
                            pending_overwrite = Some(name.clone());
                            pending_delete = None;
                            ui.ctx().request_repaint();
                        }
                        if trash_icon_button(ui, PRESET_ICON_SIZE, true, "Delete preset").clicked() {
                            pending_delete = Some(name.clone());
                            pending_overwrite = None;
                            ui.ctx().request_repaint();
                        }
                        // Extra gap (2x the trashcan width) so the next preset
                        // button is clearly separated from this button + icons.
                        ui.add_space(PRESET_ICON_SIZE * 2.0);
                    });
                }
            });
        }
        Err(e) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Could not list presets: {e}"),
            );
        }
    }

    ui.separator();
    let mut save_clicked = false;
    ui.horizontal(|ui| {
        let input = ui.add(
            egui::TextEdit::singleline(&mut preset_name)
                .hint_text("Preset name")
                .desired_width(240.0),
        );
        let valid = validate_preset_name(&preset_name).is_ok();
        let button = ui.add_enabled(valid, egui::Button::new("Save Preset"));
        save_clicked = button.clicked()
            || (valid && input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    });
    if !preset_name.trim().is_empty() {
        if let Err(e) = validate_preset_name(&preset_name) {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }
    if save_clicked {
        let name = preset_name.trim().to_string();
        match save_preset(&name, settings) {
            Ok(_) => {
                preset_name.clear();
                status = Some((true, format!("Saved preset '{name}'")));
                ui.ctx().request_repaint();
            }
            Err(e) => {
                status = Some((false, format!("Could not save preset: {e}")));
            }
        }
    } else if preset_name != previous_name {
        status = None;
    }
    if let Some((ok, msg)) = &status {
        if *ok {
            ui.label(msg);
        } else {
            ui.colored_label(ui.visuals().error_fg_color, msg);
        }
    }

    // Confirmation dialog for overwriting a preset.
    if show_overwrite_modal {
        ui.ctx().request_repaint();
        if let Some(name) = pending_overwrite.clone() {
            let mut confirmed = false;
            let mut cancelled = false;
            let modal = egui::Modal::new(ui.make_persistent_id("csw_preset_overwrite_modal"))
                .show(ui.ctx(), |ui| {
                    ui.set_width(360.0);
                    ui.heading(format!("Overwrite preset {name} with current state?"));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancelled = true;
                        }
                        if ui.button("Overwrite").clicked() {
                            confirmed = true;
                        }
                    });
                });
            if modal.should_close() || cancelled {
                pending_overwrite = None;
            } else if confirmed {
                match save_preset(&name, settings) {
                    Ok(_) => {
                        status = Some((true, format!("Overwrote preset '{name}'")));
                        pending_overwrite = None;
                        ui.ctx().request_repaint();
                    }
                    Err(e) => {
                        status = Some((
                            false,
                            format!("Could not overwrite preset '{name}': {e}"),
                        ));
                        pending_overwrite = None;
                    }
                }
            }
        }
    }

    // Confirmation dialog for deleting a preset.
    if show_delete_modal {
        // The first frame of a new egui Area is a sizing pass; make sure the
        // next frame is painted so the modal becomes visible immediately.
        ui.ctx().request_repaint();
        if let Some(name) = pending_delete.clone() {
            let mut confirmed = false;
            let mut cancelled = false;
            let modal = egui::Modal::new(ui.make_persistent_id("csw_preset_delete_modal"))
                .show(ui.ctx(), |ui| {
                    ui.set_width(320.0);
                    ui.heading("Delete preset?");
                    ui.add_space(6.0);
                    ui.label(format!("Delete preset '{name}' and its file?"));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancelled = true;
                        }
                        if ui.button("Delete").clicked() {
                            confirmed = true;
                        }
                    });
                });
            if modal.should_close() || cancelled {
                pending_delete = None;
            } else if confirmed {
                match delete_preset(&name) {
                    Ok(_) => {
                        status = Some((true, format!("Deleted preset '{name}'")));
                        pending_delete = None;
                        ui.ctx().request_repaint();
                    }
                    Err(e) => {
                        status = Some((false, format!("Could not delete preset '{name}': {e}")));
                        pending_delete = None;
                    }
                }
            }
        }
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(input_id, preset_name);
        d.insert_temp(status_id, status);
        d.insert_temp(pending_delete_id, pending_delete);
        d.insert_temp(pending_overwrite_id, pending_overwrite);
    });
    changed
}

fn mapping_display_name(mapping: Mapping) -> &'static str {
    match mapping {
        Mapping::Linear => "Linear",
        Mapping::Hyperbolic => "Hyperbolic",
        Mapping::Gravity => "Gravity",
        Mapping::Spin => "Spin",
        Mapping::Zoom => "Zoom",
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

/// A small painted floppy-disk ("save") button used to overwrite / re-apply a
/// preset.
fn save_icon_button(
    ui: &mut egui::Ui,
    size: f32,
    enabled: bool,
    hover_text: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(size, size),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let background = if hovered {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().panel_fill
    };
    if hovered {
        ui.painter().rect_filled(rect, size * 0.2, background);
    }
    let painter = ui.painter();
    let at = |x: f32, y: f32| -> egui::Pos2 {
        egui::pos2(rect.left() + x * size, rect.top() + y * size)
    };
    // Floppy-disk silhouette with the top-right corner chamfered.
    let body = vec![
        at(0.08, 0.08),
        at(0.70, 0.08),
        at(0.92, 0.30),
        at(0.92, 0.92),
        at(0.08, 0.92),
    ];
    painter.add(egui::Shape::convex_polygon(
        body,
        color,
        egui::Stroke::NONE,
    ));
    // Top shutter cut-out.
    painter.rect_filled(
        egui::Rect::from_min_max(at(0.24, 0.20), at(0.66, 0.40)),
        0.0,
        background,
    );
    // Bottom hub cut-out.
    painter.circle_filled(at(0.5, 0.68), size * 0.15, background);
    response.on_hover_text(hover_text)
}

/// Material-style "toggle on"/"toggle off" icon button for a mapping's
/// enabled state. The knob is on the right for enabled and on the left for
/// disabled.
fn mapping_toggle_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(32.0, 20.0), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.bg_fill);
    }
    let visuals = ui.visuals();
    let icon = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
    let pill = egui::Rect::from_min_max(
        egui::pos2(icon.left() + 2.0, icon.top() + 7.0),
        egui::pos2(icon.right() - 2.0, icon.top() + 17.0),
    );
    let pill_color = if enabled {
        visuals.hyperlink_color
    } else {
        visuals.weak_text_color()
    };
    let knob_center = if enabled {
        egui::pos2(icon.left() + 17.0, icon.top() + 12.0)
    } else {
        egui::pos2(icon.left() + 7.0, icon.top() + 12.0)
    };
    let painter = ui.painter();
    painter.rect_filled(pill, 5.0, pill_color);
    painter.circle_filled(knob_center, 3.0, visuals.window_fill);
    response.on_hover_text(if enabled {
        "Mapping enabled (click to disable)"
    } else {
        "Mapping disabled (click to enable)"
    })
}

/// The painted trashcan button used on mapping accordions.
fn trash_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let hover = if enabled {
        "Remove mapping"
    } else {
        "At least one mapping is required"
    };
    trash_icon_button(ui, 20.0, enabled, hover)
}

/// A small painted trashcan icon button.
fn trash_icon_button(
    ui: &mut egui::Ui,
    size: f32,
    enabled: bool,
    hover_text: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(size, size),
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
            .rect_filled(rect, size * 0.2, ui.visuals().widgets.hovered.bg_fill);
    }
    let painter = ui.painter();
    let stroke = egui::Stroke::new((size * 0.075).max(1.0), color);
    let lid_y = rect.top() + size * 0.28;
    // Lid and handle.
    painter.line_segment(
        [
            egui::pos2(rect.left() + size * 0.18, lid_y),
            egui::pos2(rect.right() - size * 0.18, lid_y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + size * 0.36, lid_y - size * 0.12),
            egui::pos2(rect.right() - size * 0.36, lid_y - size * 0.12),
        ],
        stroke,
    );
    // Body.
    painter.line_segment(
        [
            egui::pos2(rect.left() + size * 0.28, lid_y),
            egui::pos2(rect.left() + size * 0.34, rect.bottom() - size * 0.18),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.right() - size * 0.28, lid_y),
            egui::pos2(rect.right() - size * 0.34, rect.bottom() - size * 0.18),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + size * 0.34, rect.bottom() - size * 0.18),
            egui::pos2(rect.right() - size * 0.34, rect.bottom() - size * 0.18),
        ],
        stroke,
    );
    // Inner ribs.
    painter.line_segment(
        [
            egui::pos2(rect.center().x - size * 0.09, lid_y + size * 0.16),
            egui::pos2(rect.center().x - size * 0.09, rect.bottom() - size * 0.34),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.center().x + size * 0.09, lid_y + size * 0.16),
            egui::pos2(rect.center().x + size * 0.09, rect.bottom() - size * 0.34),
        ],
        stroke,
    );
    response.on_hover_text(hover_text)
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
                    Mapping::Zoom,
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

    // Zoom parameters ------------------------------------------------------
    if spec.mapping == Mapping::Zoom {
        if ui
            .add(
                egui::Slider::new(
                    &mut spec.zoom_amplitude,
                    MIN_ZOOM_AMPLITUDE..=MAX_ZOOM_AMPLITUDE,
                )
                .step_by(0.01)
                .text("Amplitude"),
            )
            .on_hover_text("Zoom factor (0.5 = half size, 1.0 = no zoom, 2.0 = 2x)")
            .changed()
        {
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(&mut spec.zoom_rate, 0.0..=MAX_ZOOM_RATE)
                    .step_by(0.01)
                    .text("Rate (Hz)"),
            )
            .on_hover_text("How fast the zoom oscillates between 1.0 and the amplitude (0 = apply amplitude directly; 0.05 to 1.0 Hz)")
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
        "Rate (Hz)",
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
fn variant_excluded_square(list: &[String], index: usize, invert: bool) -> bool {
    list.iter().any(|name| {
        parse_square_motif_variant(name).is_some_and(|(i, inv)| i == index && inv == invert)
    })
}

fn variant_excluded_hex(list: &[String], index: usize, invert: bool) -> bool {
    list.iter().any(|name| {
        parse_hex_motif_variant(name).is_some_and(|(i, inv)| i == index && inv == invert)
    })
}

fn motif_exclude_button(
    ui: &mut egui::Ui,
    texture: Option<&egui::TextureHandle>,
    name: &str,
    excluded: bool,
) -> egui::Response {
    let button = match texture {
        Some(tex) => {
            let image = egui::Image::new(tex).fit_to_exact_size(egui::vec2(40.0, 40.0));
            egui::Button::image(image)
        }
        None => egui::Button::new(name.trim_end_matches('!').to_string()),
    }
    .selected(excluded);
    ui.add(button).on_hover_text(name)
}

fn exclude_grid(ui: &mut egui::Ui, settings: &mut Settings, tiles: MotifTiles<'_>) -> bool {
    let mut changed = false;
    if settings.tiling == Tiling::HexagonalCarlsonSmith {
        for group in HEX_MOTIF_GROUPS {
            for invert in [false, true] {
                ui.horizontal(|ui| {
                    for &i in group {
                        let name = hex_variant_name(i, invert);
                        let excluded = variant_excluded_hex(&settings.hex_exclude, i, invert);
                        let texture = if invert {
                            tiles.hex_inverse.get(i)
                        } else {
                            tiles.hex.get(i)
                        };
                        if motif_exclude_button(ui, texture, &name, excluded).clicked() {
                            if excluded {
                                settings.hex_exclude.retain(|e| {
                                    !matches!(
                                        parse_hex_motif_variant(e),
                                        Some((idx, inv)) if idx == i && inv == invert
                                    )
                                });
                            } else {
                                settings.hex_exclude.push(name);
                            }
                            changed = true;
                        }
                    }
                });
            }
        }
        return changed;
    }
    for group in CARLSON_MOTIF_GROUPS {
        for invert in [false, true] {
            ui.horizontal(|ui| {
                for &i in group {
                    let name = square_variant_name(i, invert);
                    let excluded = variant_excluded_square(&settings.exclude, i, invert);
                    let texture = if invert {
                        tiles.square_inverse.get(i)
                    } else {
                        tiles.square.get(i)
                    };
                    if motif_exclude_button(ui, texture, &name, excluded).clicked() {
                        if excluded {
                            settings.exclude.retain(|e| {
                                !matches!(
                                    parse_square_motif_variant(e),
                                    Some((idx, inv)) if idx == i && inv == invert
                                )
                            });
                        } else {
                            settings.exclude.push(name);
                        }
                        changed = true;
                    }
                }
            });
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use carlson_wallpaper::settings::Settings;

    fn collect_text(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for sh in v {
                    collect_text(sh, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn pending_delete_shows_confirmation_modal() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        for pass in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 800.0),
                )),
                ..Default::default()
            };
            ctx.begin_pass(raw);
            let mut root =
                egui::Ui::new(ctx.clone(), egui::Id::unique("root"), egui::UiBuilder::new());
            if pass == 0 {
                let pending_id = root.make_persistent_id("csw_preset_pending_delete");
                ctx.data_mut(|d| d.insert_temp(pending_id, Some("Test".to_string())));
            }
            let _ = presets_section(&mut root, &mut settings);
            let mut out = ctx.end_pass();
            // No renderer here to apply font/texture uploads.
            out.textures_delta.clear();
            if pass == 1 {
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect_text(&cs.shape, &mut texts);
                }
                assert!(
                    texts.iter().any(|t| t.contains("Delete preset?")),
                    "modal heading missing; got {texts:?}"
                );
                assert!(
                    texts
                        .iter()
                        .any(|t| t.contains("Delete preset 'Test' and its file?")),
                    "modal body missing; got {texts:?}"
                );
                assert!(texts.iter().any(|t| t == "Cancel"), "Cancel button missing");
                assert!(texts.iter().any(|t| t == "Delete"), "Delete button missing");
            }
        }
    }

    #[test]
    fn pending_overwrite_shows_confirmation_modal() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        for pass in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 800.0),
                )),
                ..Default::default()
            };
            ctx.begin_pass(raw);
            let mut root =
                egui::Ui::new(ctx.clone(), egui::Id::unique("root"), egui::UiBuilder::new());
            if pass == 0 {
                let pending_id = root.make_persistent_id("csw_preset_pending_overwrite");
                ctx.data_mut(|d| d.insert_temp(pending_id, Some("Test".to_string())));
            }
            let _ = presets_section(&mut root, &mut settings);
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
            if pass == 1 {
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect_text(&cs.shape, &mut texts);
                }
                assert!(
                    texts
                        .iter()
                        .any(|t| t.contains("Overwrite preset Test with current state?")),
                    "overwrite modal wording missing; got {texts:?}"
                );
                assert!(texts.iter().any(|t| t == "Cancel"), "Cancel button missing");
                assert!(
                    texts.iter().any(|t| t == "Overwrite"),
                    "Overwrite button missing"
                );
            }
        }
    }

    /// The exclusion thumbnails must be laid out one tile family per row for
    /// both regular and inverted variants: four frowns, four T-junctions,
    /// slash/backslash, bar pairs, the remaining three, then the blank tile,
    /// each followed by its inverted row with `!` appended.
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
            let _ = exclude_grid(&mut root, &mut settings, MotifTiles { square: &[], square_inverse: &[], hex: &[], hex_inverse: &[] });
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
        assert_eq!(
            row_counts,
            vec![4, 4, 4, 4, 2, 2, 2, 2, 3, 3, 1, 1],
            "regular + inverted row per tile family"
        );
    }

    #[test]
    fn hex_exclusion_tiles_are_grouped_by_shape_rows() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        settings.tiling = Tiling::HexagonalCarlsonSmith;
        let mut row_counts: Vec<usize> = Vec::new();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                ..Default::default()
            };
            ctx.begin_pass(raw);
            let mut root = egui::Ui::new(
                ctx.clone(),
                egui::Id::unique("root"),
                egui::UiBuilder::new(),
            );
            let _ = exclude_grid(&mut root, &mut settings, MotifTiles { square: &[], square_inverse: &[], hex: &[], hex_inverse: &[] });
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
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
        assert_eq!(
            row_counts,
            vec![6, 6, 2, 2, 2, 2],
            "regular + inverted rows for hexagons, diamonds, triangles"
        );
    }
}
