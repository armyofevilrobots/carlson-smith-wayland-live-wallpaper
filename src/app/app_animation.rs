//! Animation controls for [`App`]: rates, timer state and animation ticks.

use std::time::Instant;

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
                let (Some(renderer), Some(gpu_surface)) = (gpu, s.gpu.as_mut()) else {
                    continue;
                };
                if gpu_surface.upload_dirty(renderer, pattern) {
                    gpu_surface.draw(renderer);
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
}
