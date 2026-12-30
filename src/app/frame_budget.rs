//! Frame pacing for tile-changing animations.
//!
//! The daemon renders tile changes (rotation, resorption, mutation) on demand.
//! To keep motion smooth it applies at most one tile-changing animation per
//! frame and only while that fits in an 8 ms budget; when it falls behind it
//! "declares bankruptcy" and drops the pending changes instead of catching up.

use std::time::{Duration, Instant};

/// Time budget for tile-changing animation work within a frame.
pub const FRAME_BUDGET: Duration = Duration::from_millis(8);

/// The tile-changing animation kinds, in the order of the timerfd array used
/// by the main loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnimationKind {
    Rotation,
    Resorption,
    Mutation,
}

impl AnimationKind {
    pub(crate) const ALL: [AnimationKind; 3] = [
        AnimationKind::Rotation,
        AnimationKind::Resorption,
        AnimationKind::Mutation,
    ];
}

/// Decides which tile-changing animation (if any) may run in the current
/// frame.
#[derive(Debug)]
pub(crate) struct AnimationBudget {
    frame_started: Instant,
    last_frame_cost: Duration,
    next_kind: usize,
    applied_this_frame: bool,
    dropped_this_frame: u64,
}

impl AnimationBudget {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            frame_started: now,
            last_frame_cost: Duration::ZERO,
            next_kind: 0,
            applied_this_frame: false,
            dropped_this_frame: 0,
        }
    }

    pub(crate) fn begin_frame(&mut self, now: Instant) {
        self.frame_started = now;
        self.applied_this_frame = false;
        self.dropped_this_frame = 0;
    }

    /// Finish timing a frame. `blocked` is time spent waiting on the
    /// compositor/swapchain (not our work) and is excluded from the budget.
    pub(crate) fn end_frame(&mut self, now: Instant, blocked: Duration) {
        self.last_frame_cost = now
            .saturating_duration_since(self.frame_started)
            .saturating_sub(blocked);
    }

    /// Whether the current frame is already late (previous frame work exceeded
    /// the budget, or this frame has already used it before any animation).
    pub(crate) fn is_late(&self, now: Instant) -> bool {
        self.last_frame_cost > FRAME_BUDGET
            || now.saturating_duration_since(self.frame_started) > FRAME_BUDGET
    }

    /// Pick at most one animation kind for this frame. `expirations` are the
    /// timerfd expiration counts for rotation, resorption and mutation.
    /// Returns `None` when the pending changes must be dropped (bankruptcy).
    pub(crate) fn pick(&mut self, expirations: [u64; 3], now: Instant) -> Option<AnimationKind> {
        if self.applied_this_frame {
            self.dropped_this_frame += expirations.iter().sum::<u64>();
            return None;
        }
        if self.is_late(now) {
            self.dropped_this_frame += expirations.iter().sum::<u64>();
            return None;
        }
        for offset in 0..3 {
            let idx = (self.next_kind + offset) % 3;
            let exp = expirations[idx];
            if exp == 0 {
                continue;
            }
            if exp > 1 {
                // Missed timer ticks: the frame is late, so drop every pending
                // tile change rather than catching up.
                self.dropped_this_frame += expirations.iter().sum::<u64>();
                self.next_kind = (idx + 1) % 3;
                return None;
            }
            self.next_kind = (idx + 1) % 3;
            self.applied_this_frame = true;
            return Some(AnimationKind::ALL[idx]);
        }
        None
    }

    /// Total expirations dropped during this frame (for debug logging).
    pub(crate) fn dropped_this_frame(&self) -> u64 {
        self.dropped_this_frame
    }

    /// Reset timing state (e.g. after waking from display sleep).
    pub(crate) fn reset_timing(&mut self, now: Instant) {
        self.frame_started = now;
        self.last_frame_cost = Duration::ZERO;
        self.applied_this_frame = false;
        self.dropped_this_frame = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_at_most_one_change_per_frame() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        assert_eq!(
            b.pick([1, 0, 0], t),
            Some(AnimationKind::Rotation)
        );
        // A second role in the same frame is dropped.
        assert_eq!(b.pick([1, 1, 1], t), None);
        assert_eq!(b.dropped_this_frame(), 3);
    }

    #[test]
    fn round_robins_across_animation_kinds() {
        let t0 = Instant::now();
        let mut b = AnimationBudget::new(t0);
        let expected = [
            AnimationKind::Rotation,
            AnimationKind::Resorption,
            AnimationKind::Mutation,
            AnimationKind::Rotation,
        ];
        for (i, want) in expected.into_iter().enumerate() {
            let now = t0 + Duration::from_millis(16 * i as u64);
            b.begin_frame(now);
            assert_eq!(b.pick([1, 1, 1], now), Some(want));
            b.end_frame(now + Duration::from_millis(1), Duration::ZERO);
        }
    }

    #[test]
    fn drops_all_when_timer_ticks_were_missed() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        assert_eq!(b.pick([2, 1, 0], t), None);
        assert_eq!(b.dropped_this_frame(), 3);
    }

    #[test]
    fn drops_when_previous_frame_was_late() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        b.end_frame(t + Duration::from_millis(9), Duration::ZERO); // > 8 ms
        b.begin_frame(t + Duration::from_millis(10));
        assert_eq!(b.pick([1, 0, 0], t + Duration::from_millis(10)), None);
    }

    #[test]
    fn drops_when_current_frame_already_used_the_budget() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        // 9 ms elapsed in this frame before any animation.
        assert_eq!(b.pick([1, 0, 0], t + Duration::from_millis(9)), None);
        // On a fresh frame it applies.
        b.begin_frame(t + Duration::from_millis(20));
        assert_eq!(
            b.pick([1, 0, 0], t + Duration::from_millis(20)),
            Some(AnimationKind::Rotation)
        );
    }

    #[test]
    fn blocked_time_is_not_counted_as_frame_work() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        // 20 ms wall clock, of which 17 ms was waiting for the compositor.
        b.end_frame(t + Duration::from_millis(20), Duration::from_millis(17));
        b.begin_frame(t + Duration::from_millis(20));
        assert_eq!(
            b.pick([1, 0, 0], t + Duration::from_millis(20)),
            Some(AnimationKind::Rotation)
        );
    }

    #[test]
    fn resumes_after_an_on_time_frame() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        b.end_frame(t + Duration::from_millis(9), Duration::ZERO);
        b.begin_frame(t + Duration::from_millis(16));
        assert_eq!(b.pick([1, 0, 0], t + Duration::from_millis(16)), None);
        b.end_frame(t + Duration::from_millis(17), Duration::ZERO); // fast frame
        b.begin_frame(t + Duration::from_millis(32));
        assert_eq!(
            b.pick([1, 0, 0], t + Duration::from_millis(32)),
            Some(AnimationKind::Rotation)
        );
    }

    #[test]
    fn reset_timing_clears_late_state() {
        let t = Instant::now();
        let mut b = AnimationBudget::new(t);
        b.begin_frame(t);
        b.end_frame(t + Duration::from_millis(50), Duration::ZERO);
        b.reset_timing(t + Duration::from_millis(60));
        b.begin_frame(t + Duration::from_millis(60));
        assert_eq!(
            b.pick([1, 0, 0], t + Duration::from_millis(60)),
            Some(AnimationKind::Rotation)
        );
    }
}
