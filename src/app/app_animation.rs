//! Animation controls for [`App`]: rates, timer state and animation ticks.

use crate::app::App;
use crate::settings::ScheduleType;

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
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            let rects = pattern.resorb(count);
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
                std::time::Instant::now(),
            );
        }
    }

    fn tick_mutations(&mut self, count: usize) {
        if count == 0 || self.mutation_rate == 0 || self.asleep {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            let rects = pattern.mutate(count);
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
                std::time::Instant::now(),
            );
        }
    }

    fn tick(&mut self, count: usize) {
        if count == 0 || self.rate == 0 || self.asleep {
            return;
        }
        for s in &mut self.surfaces {
            let Some(pattern) = s.pattern.as_mut() else {
                continue;
            };
            if s.buffer.is_none() || s.canvas.is_empty() {
                continue;
            }
            let rects = pattern.rotate(count);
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
                std::time::Instant::now(),
            );
        }
    }
}
