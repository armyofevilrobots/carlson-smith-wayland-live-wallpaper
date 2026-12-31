//! Animation controls for [`App`]: rates, timer state and animation ticks.

use std::time::Instant;

use crate::app::frame_budget::AnimationKind;
use crate::app::App;
use crate::settings::ScheduleType;
use crate::truchet::{Pattern, Rect};

/// Animation rates, timer state and per-tick operations.
///
/// Implemented for [`App`]; kept in its own file so the animation code is
/// separate from the Wayland state and settings handling.
pub trait AppAnimation {
    fn rotation_rate(&self) -> usize;
    fn rotation_type(&self) -> ScheduleType;
    fn resorption_rate(&self) -> usize;
    fn resorption_type(&self) -> ScheduleType;
    fn mutation_rate(&self) -> usize;
    fn mutation_type(&self) -> ScheduleType;
    fn take_timers_dirty(&mut self) -> bool;
    /// Begin timing a frame (called right after the event loop's poll).
    fn begin_frame(&mut self);
    /// Finish timing a frame (called after pending redraws are presented).
    fn end_frame(&mut self);
    /// Apply at most one pending rotation/resorption/mutation tick within the
    /// frame budget; drops the rest when the app is falling behind.
    fn apply_animation_ticks(&mut self, expirations: [u64; 3]);
    /// Clear frame pacing state (e.g. after waking from display sleep).
    fn reset_frame_budget(&mut self);
    /// Whether the animation timer should run (sinusoidal wave with a
    /// non-zero cycle, or a gravity field with a non-zero spin rate, and not
    /// asleep).
    fn animation_active(&self) -> bool;
    /// Advance the sinusoidal wave phase / gravity spin time and redraw.
    fn tick_animation(&mut self);

    /// Resorb `count` random tiles (subdivide or rejoin).
    fn tick_resorptions(&mut self, count: usize);
    /// Replace the motif of `count` random tiles.
    fn tick_mutations(&mut self, count: usize);
    /// Rotate `count` random tiles by 90 degrees.
    fn tick(&mut self, count: usize);
}

impl AppAnimation for App {
    fn rotation_rate(&self) -> usize {
        self.rate
    }
    fn rotation_type(&self) -> ScheduleType {
        self.rotation_type
    }
    fn resorption_rate(&self) -> usize {
        self.resorption_rate
    }
    fn resorption_type(&self) -> ScheduleType {
        self.resorption_type
    }
    fn mutation_rate(&self) -> usize {
        self.mutation_rate
    }
    fn mutation_type(&self) -> ScheduleType {
        self.mutation_type
    }
    fn take_timers_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.timers_dirty, false)
    }

    fn begin_frame(&mut self) {
        self.frame_blocked = std::time::Duration::ZERO;
        self.animation_budget.begin_frame(Instant::now());
    }

    fn end_frame(&mut self) {
        self.animation_budget
            .end_frame(Instant::now(), self.frame_blocked);
    }

    fn apply_animation_ticks(&mut self, expirations: [u64; 3]) {
        let Some(kind) = self.animation_budget.pick(expirations, Instant::now()) else {
            if crate::app::debug_animation() {
                let dropped = self.animation_budget.dropped_this_frame();
                if dropped > 0 {
                    eprintln!("animation: declaring bankruptcy, dropped {dropped} change(s)");
                }
            }
            return;
        };
        match kind {
            AnimationKind::Rotation => {
                let count = match self.rotation_type {
                    ScheduleType::Batch => self.rate,
                    ScheduleType::Continuous => 1,
                };
                self.tick(count);
            }
            AnimationKind::Resorption => {
                let count = match self.resorption_type {
                    ScheduleType::Batch => self.resorption_rate,
                    ScheduleType::Continuous => 1,
                };
                self.tick_resorptions(count);
            }
            AnimationKind::Mutation => {
                let count = match self.mutation_type {
                    ScheduleType::Batch => self.mutation_rate,
                    ScheduleType::Continuous => 1,
                };
                self.tick_mutations(count);
            }
        }
    }

    fn reset_frame_budget(&mut self) {
        self.animation_budget.reset_timing(Instant::now());
    }

    fn animation_active(&self) -> bool {
        if self.asleep {
            return false;
        }
        self.cfg.mappings.has_sinusoidal_cycle()
            || self.cfg.mappings.has_spin_rate()
            || self.cfg.mappings.has_perlin_rate()
            || self.cfg.mappings.has_zoom_rate()
    }

    fn tick_animation(&mut self) {
        if !self.animation_active() {
            return;
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_animation_tick)
            .as_secs_f64()
            .min(0.1);
        self.last_animation_tick = now;
        self.animation_time += dt;

        // CPU fallback warps the whole canvas: refresh it only at the existing
        // warp throttle interval. GPU surfaces just get new uniform values.
        let cpu_due =
            now.duration_since(self.last_cpu_animation) >= crate::truchet::warp::WARP_MIN_INTERVAL;
        if cpu_due {
            self.last_cpu_animation = now;
        }
        for s in &mut self.surfaces {
            if s.gpu.is_some() {
                if let (Some(renderer), Some(gpu_surface)) = (&self.gpu, s.gpu.as_mut()) {
                    gpu_surface.set_animation_time(renderer, self.animation_time as f32);
                }
                s.needs_redraw = true;
                continue;
            }
            if !cpu_due {
                continue;
            }
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            pattern.set_animation_time(self.animation_time);
            let full = Rect {
                x: 0,
                y: 0,
                w: s.width,
                h: s.height,
            };
            pattern.downsample_into(&mut s.canvas, full);
            Self::commit_surface_canvas(
                &mut self.pool,
                &self.qh,
                s,
                &[full],
                self.retry_delay,
                Instant::now(),
            );
        }
    }

    fn tick_resorptions(&mut self, count: usize) {
        if count == 0 || self.resorption_rate == 0 || self.asleep {
            return;
        }
        self.tick_surfaces(|pattern| pattern.resorb(count));
    }

    fn tick_mutations(&mut self, count: usize) {
        if count == 0 || self.mutation_rate == 0 || self.asleep {
            return;
        }
        self.tick_surfaces(|pattern| pattern.mutate(count));
    }

    fn tick(&mut self, count: usize) {
        if count == 0 || self.rate == 0 || self.asleep {
            return;
        }
        self.tick_surfaces(|pattern| pattern.rotate(count));
    }
}

impl App {
    /// Run an animation operation on every surface and present the result.
    ///
    /// GPU surfaces upload only the changed torus regions and draw a new
    /// frame; CPU fallback surfaces repaint their shadow canvas and commit the
    /// returned dirty rects.
    fn tick_surfaces<F>(&mut self, op: F)
    where
        F: Fn(&mut Pattern) -> Vec<Rect>,
    {
        let gpu = self.gpu.as_ref();
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.gpu.is_some() {
                let _ = op(pattern);
                let rendered = match (gpu, s.gpu.as_mut()) {
                    (Some(renderer), Some(gpu_surface)) => {
                        if pattern.has_pending_tile_changes() {
                            gpu_surface.render_tiles(renderer, pattern);
                            let _ = pattern.take_torus_dirty();
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if rendered {
                    s.needs_redraw = true;
                }
                continue;
            }
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            let rects = op(pattern);
            if rects.is_empty() {
                continue;
            }
            for &r in &rects {
                pattern.downsample_into(&mut s.canvas, r);
            }
            Self::commit_surface_canvas(
                &mut self.pool,
                &self.qh,
                s,
                &rects,
                self.retry_delay,
                Instant::now(),
            );
        }
    }

    /// Present any pending GPU frames. All animation roles handled in one poll
    /// iteration coalesce into a single draw per surface.
    pub fn flush_redraws(&mut self) {
        let Some(renderer) = &self.gpu else {
            for s in &mut self.surfaces {
                s.needs_redraw = false;
            }
            return;
        };
        for s in &mut self.surfaces {
            if !s.needs_redraw {
                continue;
            }
            if let Some(gpu_surface) = s.gpu.as_mut() {
                self.frame_blocked += gpu_surface.draw(renderer);
            }
            s.needs_redraw = false;
        }
    }
}
