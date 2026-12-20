//! The Settings window UI, drawn inside the eframe root viewport.

use carlson_wallpaper::settings::{Settings, CARLSON_MOTIF_NAMES};use eframe::egui;

/// Build the settings UI inside the root viewport's `ui`.
/// Returns (settings_changed, close_requested).
pub fn show(ui: &mut egui::Ui, settings: &mut Settings, theme_names: &[String]) -> (bool, bool) {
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
            ui.heading("Background");
            ui.add_space(4.0);

            // Theme ---------------------------------------------------------
            ui.horizontal(|ui| {
                ui.label("Theme");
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

            // Foreground / background colors --------------------------------
            let (fg, bg) = settings.resolve_colors().unwrap_or((0xFF000000, 0xFF22304F));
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

            // Gradient ------------------------------------------------------
            ui.horizontal(|ui| {
                ui.label("Gradient");
                let options = ["none", "left", "right", "radius", "radius-inv"];
                let mut sel = settings.gradient.clone();
                egui::ComboBox::from_id_salt("gradient_combo")
                    .selected_text(sel.clone())
                    .show_ui(ui, |ui| {
                        for o in options {
                            ui.selectable_value(&mut sel, o.to_string(), o);
                        }
                    });
                if sel != settings.gradient {
                    settings.gradient = sel;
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

            ui.separator();
            ui.heading("Animation");
            ui.horizontal(|ui| {
                ui.label("Rotation rate");
                if ui
                    .add(egui::DragValue::new(&mut settings.rotation_rate).range(0..=1000))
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
                    .add(egui::DragValue::new(&mut settings.resorption_rate).range(0..=1000))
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
                    .add(egui::DragValue::new(&mut settings.mutation_rate).range(0..=1000))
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

            ui.separator();
            egui::CollapsingHeader::new("Exclude motifs")
                .default_open(false)
                .show(ui, |ui| {
                    ui.label("These tiles (and their inverses) won't be placed:");
                    egui::Grid::new("exclude_grid")
                        .num_columns(5)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            for (i, name) in CARLSON_MOTIF_NAMES.iter().copied().enumerate() {
                                let mut excluded = settings.exclude.iter().any(|e| e == name);
                                if ui.checkbox(&mut excluded, name).changed() {
                                    if excluded {
                                        if !settings.exclude.iter().any(|e| e == name) {
                                            settings.exclude.push(name.to_string());
                                        }
                                    } else {
                                        settings.exclude.retain(|e| e != name);
                                    }
                                    changed = true;
                                }
                                if (i + 1) % 5 == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                });

            if ui.checkbox(&mut settings.debug_tiles, "Debug tile borders").changed() {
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
