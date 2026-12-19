//! The Settings GUI: an egui window rendered onto a layer-shell surface.
//!
//! Input events from the Wayland seat are translated into egui events, the
//! settings are edited in-place, and each frame is painted headlessly (see
//! [`render`]) into a BGRA buffer the caller uploads via `wl_shm`.

pub mod render;
pub mod theme;

use std::time::{Duration, Instant};

use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym, Modifiers};
use smithay_client_toolkit::seat::pointer::{AxisScroll, PointerEvent, PointerEventKind};

use crate::args::all_theme_names;
use crate::config::Settings;
use crate::truchet::CARLSON_MOTIF_NAMES;

pub const WINDOW_TITLE: &str = "Settings";
/// Extra margin around the window to include its drop shadow in the readback.
const SHADOW_MARGIN: f32 = 32.0;

pub struct FrameOutput {
    /// Premultiplied BGRA pixels for `rect`.
    pub pixels: Vec<u8>,
    /// Where to blit `pixels` in the surface canvas (x, y, w, h).
    pub rect: (u32, u32, u32, u32),
    /// How long until egui wants another frame (for animations).
    pub repaint_after: Duration,
}

pub struct Gui {
    pub ctx: egui::Context,
    renderer: Option<render::GuiRenderer>,
    events: Vec<egui::Event>,
    pointer_pos: egui::Pos2,
    modifiers: egui::Modifiers,
    start: Instant,
    theme_names: Vec<String>,
    /// Last painted window rect (surface coordinates), for the input region.
    pub window_rect: Option<egui::Rect>,
    pub settings_changed: bool,
    pub close_requested: bool,
    /// Set when the window position was written into `Settings` this frame.
    pub position_dirty: bool,
}

impl Gui {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let renderer = match render::GuiRenderer::new() {
            Ok(r) => Some(r),
            Err(e) => {
                eprintln!("warning: Settings GUI disabled (no EGL/GLES): {e}");
                None
            }
        };
        Self {
            ctx,
            renderer,
            events: Vec::new(),
            pointer_pos: egui::Pos2::ZERO,
            modifiers: egui::Modifiers::default(),
            start: Instant::now(),
            theme_names: all_theme_names(),
            window_rect: None,
            settings_changed: false,
            close_requested: false,
            position_dirty: false,
        }
    }

    pub fn renderer_available(&self) -> bool {
        self.renderer.is_some()
    }

    // ---- input translation ------------------------------------------------

    pub fn pointer_event(&mut self, event: &PointerEvent) {
        let pos = egui::pos2(event.position.0 as f32, event.position.1 as f32);
        match &event.kind {
            PointerEventKind::Enter { .. } => {
                self.pointer_pos = pos;
                self.events.push(egui::Event::PointerMoved(pos));
            }
            PointerEventKind::Leave { .. } => {
                self.events.push(egui::Event::PointerGone);
            }
            PointerEventKind::Motion { .. } => {
                self.pointer_pos = pos;
                self.events.push(egui::Event::PointerMoved(pos));
            }
            PointerEventKind::Press { button, .. } => {
                self.events.push(egui::Event::PointerButton {
                    pos,
                    button: map_button(*button),
                    pressed: true,
                    modifiers: self.modifiers,
                });
            }
            PointerEventKind::Release { button, .. } => {
                self.events.push(egui::Event::PointerButton {
                    pos,
                    button: map_button(*button),
                    pressed: false,
                    modifiers: self.modifiers,
                });
            }
            PointerEventKind::Axis { horizontal, vertical, .. } => {
                let delta = egui::vec2(
                    -axis_delta(horizontal) as f32,
                    -axis_delta(vertical) as f32,
                );
                if delta != egui::Vec2::ZERO {
                    self.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: self.modifiers,
                    });
                }
            }
        }
    }

    pub fn key_press(&mut self, event: &KeyEvent) {
        if let Some(key) = map_key(event.keysym) {
            self.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: self.modifiers,
            });
        }
        if let Some(text) = &event.utf8 {
            if !text.is_empty() && text.chars().all(|c| !c.is_control()) {
                self.events.push(egui::Event::Text(text.clone()));
            }
        }
    }

    pub fn key_release(&mut self, event: &KeyEvent) {
        if let Some(key) = map_key(event.keysym) {
            self.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: self.modifiers,
            });
        }
    }

    pub fn update_modifiers(&mut self, m: Modifiers) {
        self.modifiers = egui::Modifiers {
            alt: m.alt,
            ctrl: m.ctrl,
            shift: m.shift,
            mac_cmd: false,
            command: m.logo,
        };
    }

    pub fn focus_lost(&mut self) {
        self.events.push(egui::Event::WindowFocused(false));
    }

    // ---- frame ------------------------------------------------------------

    /// Run one egui frame, editing `settings` in place. Returns the pixels to
    /// blit, or `None` if the renderer is unavailable.
    pub fn run_frame(
        &mut self,
        settings: &mut Settings,
        output_name: &str,
        screen: (u32, u32),
        scale: f32,
    ) -> Option<FrameOutput> {
        let renderer = self.renderer.as_mut()?;
        let (w, h) = (screen.0.max(1), screen.1.max(1));

        if let Ok((fg, bg)) = settings.resolve_colors() {
            self.ctx.set_visuals(theme::visuals_for(fg, bg));
        }

        let mut events = std::mem::take(&mut self.events);
        events.insert(0, egui::Event::ModifiersChanged(self.modifiers));
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w as f32, h as f32),
            )),
            events,
            time: Some(self.start.elapsed().as_secs_f64()),
            focused: true,
            ..Default::default()
        };
        if let Some(vp) = raw.viewports.get_mut(&egui::ViewportId::ROOT) {
            vp.native_pixels_per_point = Some(scale);
        }

        self.settings_changed = false;
        self.close_requested = false;
        self.position_dirty = false;

        self.ctx.begin_pass(raw);
        let (changed, close, rect) = settings_window(
            &self.ctx,
            settings,
            output_name,
            w,
            h,
            &self.theme_names,
        );
        let full_output = self.ctx.end_pass();
        self.settings_changed = changed;
        self.close_requested = close;

        // Track the window rect for the input region + position persistence.
        self.window_rect = rect;
        if let Some(r) = rect {
            let pos = [r.min.x, r.min.y];
            if settings.gui.positions.get(output_name).copied() != Some(pos) {
                settings.gui.positions.insert(output_name.to_string(), pos);
                self.position_dirty = true;
            }
        }

        let ppp = full_output.pixels_per_point;
        let clipped = self.ctx.tessellate(full_output.shapes, ppp);
        let mut textures_delta = full_output.textures_delta;

        // Read back the window plus a shadow margin, clamped to the surface.
        let read_rect = match rect {
            Some(r) => {
                let x0 = (r.min.x - SHADOW_MARGIN).max(0.0).floor() as u32;
                let y0 = (r.min.y - SHADOW_MARGIN).max(0.0).floor() as u32;
                let x1 = (r.max.x + SHADOW_MARGIN).min(w as f32).ceil() as u32;
                let y1 = (r.max.y + SHADOW_MARGIN).min(h as f32).ceil() as u32;
                (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
            }
            None => (0, 0, 0, 0),
        };

        let pixels = renderer
            .paint([w, h], ppp, &clipped, &mut textures_delta, read_rect)
            .ok()?;
        let repaint_after = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(Duration::from_secs(3600));
        Some(FrameOutput {
            pixels: pixels.to_vec(),
            rect: read_rect,
            repaint_after,
        })
    }
}

fn map_button(button: u32) -> egui::PointerButton {
    // Linux input event codes: BTN_LEFT=0x110, BTN_RIGHT=0x111, BTN_MIDDLE=0x112.
    match button {
        0x110 => egui::PointerButton::Primary,
        0x111 => egui::PointerButton::Secondary,
        0x112 => egui::PointerButton::Middle,
        _ => egui::PointerButton::Primary,
    }
}

fn axis_delta(scroll: &AxisScroll) -> f64 {
    if scroll.value120 != 0 {
        scroll.value120 as f64 / 120.0 * 20.0
    } else if scroll.discrete != 0 {
        scroll.discrete as f64 * 20.0
    } else {
        scroll.absolute
    }
}

fn map_key(keysym: Keysym) -> Option<egui::Key> {
    match keysym.raw() {
        0xff0d | 0xff8d => Some(egui::Key::Enter), // Return / KP_Enter
        0xff1b => Some(egui::Key::Escape),
        0xff09 => Some(egui::Key::Tab),
        0xff08 => Some(egui::Key::Backspace),
        0xffff => Some(egui::Key::Delete),
        0xff63 => Some(egui::Key::Insert),
        0xff50 => Some(egui::Key::Home),
        0xff57 => Some(egui::Key::End),
        0xff55 => Some(egui::Key::PageUp),
        0xff56 => Some(egui::Key::PageDown),
        0xff51 => Some(egui::Key::ArrowLeft),
        0xff53 => Some(egui::Key::ArrowRight),
        0xff52 => Some(egui::Key::ArrowUp),
        0xff54 => Some(egui::Key::ArrowDown),
        _ => keysym
            .key_char()
            .and_then(|c| egui::Key::from_name(&c.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headless smoke test of the EGL + egui pipeline. Skips (passes) when no
    /// EGL/GLES is available so it doesn't fail on GPU-less machines.
    #[test]
    fn gui_renders_a_frame_headlessly() {
        let mut gui = Gui::new();
        if !gui.renderer_available() {
            eprintln!("skipping: no EGL/GLES renderer");
            return;
        }
        let mut settings = Settings::default();
        // The first frame is an invisible sizing pass; egui paints on the next.
        // Use a large surface to regression-test the readback Y-flip.
        let mut out = None;
        for _ in 0..4 {
            out = gui.run_frame(&mut settings, "test-output", (5120, 1383), 1.0);
        }
        let out = out.expect("frame should render");
        assert!(out.rect.2 > 0 && out.rect.3 > 0, "window rect should be non-empty");
        assert_eq!(out.pixels.len(), (out.rect.2 * out.rect.3 * 4) as usize);
        // Some pixels must be non-transparent (the window itself).
        assert!(out.pixels.chunks_exact(4).any(|p| p[3] != 0));
        assert!(gui.window_rect.is_some());
    }

    #[test]
    fn theme_visuals_do_not_panic() {
        let _ = theme::visuals_for(0xFF000000, 0xFF22304F);
        let _ = theme::visuals_for(0xFFE6E9EF, 0xFFEFF1F5);
    }
}

/// Build the Settings window. Returns (settings_changed, close_requested, window_rect).
fn settings_window(
    ctx: &egui::Context,
    settings: &mut Settings,
    output_name: &str,
    screen_w: u32,
    screen_h: u32,
    theme_names: &[String],
) -> (bool, bool, Option<egui::Rect>) {
    let mut changed = false;
    let mut close = false;

    let default_pos = settings
        .gui
        .positions
        .get(output_name)
        .map(|&[x, y]| egui::pos2(x, y))
        .unwrap_or_else(|| egui::pos2(screen_w as f32 - 440.0, 24.0));
    // Keep the remembered position on-screen.
    let default_pos = egui::pos2(
        default_pos.x.clamp(0.0, (screen_w as f32 - 200.0).max(0.0)),
        default_pos.y.clamp(0.0, (screen_h as f32 - 100.0).max(0.0)),
    );

    let window = egui::Window::new(WINDOW_TITLE)
        .default_pos(default_pos)
        .default_size([420.0, 560.0])
        .movable(true)
        .collapsible(false)
        .resizable(true)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Background");
                ui.add_space(4.0);

                // Theme -----------------------------------------------------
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

                // Foreground / background colors ---------------------------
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

                // Gradient --------------------------------------------------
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

                // Probability / tile size / passes -------------------------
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
                ui.heading("Tiles");
                ui.label("Exclude motifs (and their inverses):");
                for name in CARLSON_MOTIF_NAMES {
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
                }

                if ui.checkbox(&mut settings.debug_tiles, "Debug tile borders").changed() {
                    changed = true;
                }

                ui.separator();
                ui.horizontal(|ui| {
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
        });

    let rect = window.map(|r| r.response.rect);
    (changed, close, rect)
}
