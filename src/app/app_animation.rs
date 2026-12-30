//! Animation controls for [`App`]: rates, timer state and animation ticks.

use std::time::Instant;

use crate::app::App;
use crate::settings::{Mapping, ScheduleType};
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
    /// Whether the sinusoidal wave animation should run (non-zero cycle,
    /// sinusoidal mapping, and not asleep).
    fn wave_active(&self) -> bool;
    /// Advance the sinusoidal wave phase and redraw.
    fn tick_wave(&mut self);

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

    fn wave_active(&self) -> bool {
        self.wave_rate != 0.0
            && !self.asleep
            && matches!(
                self.cfg.mapping,
                Mapping::Sinusoidal | Mapping::SinusoidalAngle
            )
    }

    fn tick_wave(&mut self) {
        if !self.wave_active() {
            return;
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_wave_tick)
            .as_secs_f64()
            .min(0.1);
        self.last_wave_tick = now;
        let phase = (self.sinusoidal_phase + std::f64::consts::TAU * self.wave_rate * dt)
            .rem_euclid(std::f64::consts::TAU);
        self.sinusoidal_phase = phase;
        let phase_f = phase as f32;

        // CPU fallback warps the whole canvas: refresh it only at the existing
        // warp throttle interval. GPU surfaces just get a new uniform value.
        let cpu_due =
            now.duration_since(self.last_cpu_wave) >= crate::truchet::warp::WARP_MIN_INTERVAL;
        if cpu_due {
            self.last_cpu_wave = now;
        }
        for s in &mut self.surfaces {
            if s.gpu.is_some() {
                if let (Some(renderer), Some(gpu_surface)) = (&self.gpu, s.gpu.as_mut()) {
                    gpu_surface.set_sinusoidal_phase(renderer, phase_f);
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
            pattern.set_sinusoidal_phase(phase);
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
                let uploaded = match (gpu, s.gpu.as_mut()) {
                    (Some(renderer), Some(gpu_surface)) => {
                        gpu_surface.upload_dirty(renderer, pattern)
                    }
                    _ => false,
                };
                if uploaded {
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
                gpu_surface.draw(renderer);
            }
            s.needs_redraw = false;
        }
    }
}
