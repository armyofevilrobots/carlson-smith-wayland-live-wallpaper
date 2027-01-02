//! The [`Pattern`] facade over the square Carlson-Smith engine
//! ([`crate::square::SquarePattern`]) and the hexagonal Carlson-Smith engine
//! ([`crate::hex::HexPattern`]).
//!
//! Both engines expose the same retained-pattern API used by the daemon, the
//! Settings GUI and the offline media outputs.

use crate::config::{Config, Tiling};
use crate::hex::HexPattern;
use crate::raster::Rect;
use crate::square::SquarePattern;
use crate::tiles::{HexTileInstance, TileInstance};

enum PatternInner {
    Square(SquarePattern),
    Hex(HexPattern),
}

pub struct Pattern {
    w: usize,
    h: usize,
    inner: PatternInner,
}

impl Pattern {
    /// Create a pattern with a time-sourced seed.
    pub fn new(w: usize, h: usize, cfg: Config) -> Self {
        let inner = if cfg.tiling.is_hexagonal() {
            PatternInner::Hex(HexPattern::new(w, h, cfg))
        } else {
            PatternInner::Square(SquarePattern::new(w, h, cfg))
        };
        Self { w, h, inner }
    }

    /// Create a pattern with an explicit deterministic seed.
    pub fn with_seed(w: usize, h: usize, cfg: Config, seed: u64) -> Self {
        let inner = if cfg.tiling.is_hexagonal() {
            PatternInner::Hex(HexPattern::with_seed(w, h, cfg, seed))
        } else {
            PatternInner::Square(SquarePattern::with_seed(w, h, cfg, seed))
        };
        Self { w, h, inner }
    }

    /// Create a GPU-source pattern: tile state only, no CPU supersampled
    /// buffer.
    pub fn new_gpu_source(w: usize, h: usize, cfg: Config) -> Self {
        let inner = if cfg.tiling.is_hexagonal() {
            PatternInner::Hex(HexPattern::new_gpu_source(w, h, cfg))
        } else {
            PatternInner::Square(SquarePattern::new_gpu_source(w, h, cfg))
        };
        Self { w, h, inner }
    }

    /// The tiling this pattern was built with.
    pub fn tiling(&self) -> Tiling {
        self.config().tiling
    }

    /// The pattern's effective configuration (including clamped passes/base).
    pub fn config(&self) -> &Config {
        match &self.inner {
            PatternInner::Square(s) => &s.cfg,
            PatternInner::Hex(h) => &h.cfg,
        }
    }

    pub fn width(&self) -> usize {
        self.w
    }

    pub fn height(&self) -> usize {
        self.h
    }

    /// The tile grid's extent in output pixels (the pattern's torus period).
    pub fn grid(&self) -> (usize, usize) {
        match &self.inner {
            PatternInner::Square(s) => s.grid(),
            PatternInner::Hex(h) => h.grid(),
        }
    }

    /// Position of the screen's top-left corner inside the torus grid.
    pub fn view(&self) -> (usize, usize) {
        match &self.inner {
            PatternInner::Square(s) => s.view(),
            PatternInner::Hex(h) => h.view(),
        }
    }

    pub fn changed_tile_rects(&self) -> Vec<Rect> {
        match &self.inner {
            PatternInner::Square(s) => s.changed_tile_rects(),
            PatternInner::Hex(h) => h.changed_tile_rects(),
        }
    }

    pub fn changed_tile_rects_in(&self, dirty: &[Rect]) -> Vec<Rect> {
        match &self.inner {
            PatternInner::Square(s) => s.changed_tile_rects_in(dirty),
            PatternInner::Hex(h) => h.changed_tile_rects_in(dirty),
        }
    }

    pub fn has_pending_tile_changes(&self) -> bool {
        match &self.inner {
            PatternInner::Square(s) => s.has_pending_tile_changes(),
            PatternInner::Hex(h) => h.has_pending_tile_changes(),
        }
    }

    pub fn take_torus_dirty(&mut self) -> Vec<Rect> {
        match &mut self.inner {
            PatternInner::Square(s) => s.take_torus_dirty(),
            PatternInner::Hex(h) => h.take_torus_dirty(),
        }
    }

    pub fn torus_rgba(&self) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.torus_rgba(),
            PatternInner::Hex(h) => h.torus_rgba(),
        }
    }

    pub fn torus_rgba_rect(&self, rect: Rect) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.torus_rgba_rect(rect),
            PatternInner::Hex(h) => h.torus_rgba_rect(rect),
        }
    }

    pub fn torus_rgba_from_buffer(&self, rect: Rect) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.torus_rgba_from_buffer(rect),
            PatternInner::Hex(h) => h.torus_rgba_from_buffer(rect),
        }
    }

    pub fn torus_rect_needs_wrap(&self, rect: Rect) -> bool {
        match &self.inner {
            PatternInner::Square(s) => s.torus_rect_needs_wrap(rect),
            PatternInner::Hex(h) => h.torus_rect_needs_wrap(rect),
        }
    }

    pub fn torus_bgra(&self) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.torus_bgra(),
            PatternInner::Hex(h) => h.torus_bgra(),
        }
    }

    pub fn torus_bgra_rect(&self, rect: Rect) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.torus_bgra_rect(rect),
            PatternInner::Hex(h) => h.torus_bgra_rect(rect),
        }
    }

    pub fn torus_buffer_bgra(&self) -> &[u8] {
        match &self.inner {
            PatternInner::Square(s) => s.torus_buffer_bgra(),
            PatternInner::Hex(h) => h.torus_buffer_bgra(),
        }
    }

    pub fn torus_buffer_stride(&self) -> usize {
        match &self.inner {
            PatternInner::Square(s) => s.torus_buffer_stride(),
            PatternInner::Hex(h) => h.torus_buffer_stride(),
        }
    }

    pub fn downsample_full(&self) -> Vec<u8> {
        match &self.inner {
            PatternInner::Square(s) => s.downsample_full(),
            PatternInner::Hex(h) => h.downsample_full(),
        }
    }

    pub fn downsample_into(&self, canvas: &mut [u8], rect: Rect) {
        match &self.inner {
            PatternInner::Square(s) => s.downsample_into(canvas, rect),
            PatternInner::Hex(h) => h.downsample_into(canvas, rect),
        }
    }

    pub fn rotate(&mut self, n: usize) -> Vec<Rect> {
        match &mut self.inner {
            PatternInner::Square(s) => s.rotate(n),
            PatternInner::Hex(h) => h.rotate(n),
        }
    }

    pub fn mutate(&mut self, count: usize) -> Vec<Rect> {
        match &mut self.inner {
            PatternInner::Square(s) => s.mutate(count),
            PatternInner::Hex(h) => h.mutate(count),
        }
    }

    pub fn resorb(&mut self, n: usize) -> Vec<Rect> {
        match &mut self.inner {
            PatternInner::Square(s) => s.resorb(n),
            PatternInner::Hex(h) => h.resorb(n),
        }
    }

    pub fn set_animation_time(&mut self, animation_time: f64) {
        match &mut self.inner {
            PatternInner::Square(s) => s.set_animation_time(animation_time),
            PatternInner::Hex(h) => h.set_animation_time(animation_time),
        }
    }

    pub fn refresh_warp_now(&mut self) -> Option<Rect> {
        match &mut self.inner {
            PatternInner::Square(s) => s.refresh_warp_now(),
            PatternInner::Hex(h) => h.refresh_warp_now(),
        }
    }

    /// Square tile snapshot (empty for the hexagonal tiling).
    pub fn tile_instances(&self) -> Vec<TileInstance> {
        match &self.inner {
            PatternInner::Square(s) => s.tile_instances(),
            PatternInner::Hex(_) => Vec::new(),
        }
    }

    /// Hexagonal tile snapshot (empty for the square tiling).
    pub fn hex_tile_instances(&self) -> Vec<HexTileInstance> {
        match &self.inner {
            PatternInner::Square(_) => Vec::new(),
            PatternInner::Hex(h) => h.hex_tile_instances(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn periodic_source(&self) -> Vec<u32> {
        match &self.inner {
            PatternInner::Square(s) => s.periodic_source(),
            PatternInner::Hex(h) => h.periodic_source(),
        }
    }

    #[cfg(test)]
    pub(crate) fn square(&self) -> &SquarePattern {
        match &self.inner {
            PatternInner::Square(s) => s,
            PatternInner::Hex(_) => panic!("not a square pattern"),
        }
    }

    #[cfg(test)]
    pub(crate) fn square_mut(&mut self) -> &mut SquarePattern {
        match &mut self.inner {
            PatternInner::Square(s) => s,
            PatternInner::Hex(_) => panic!("not a square pattern"),
        }
    }

    #[cfg(test)]
    pub(crate) fn hex(&self) -> &HexPattern {
        match &self.inner {
            PatternInner::Hex(h) => h,
            PatternInner::Square(_) => panic!("not a hex pattern"),
        }
    }

    #[cfg(test)]
    pub(crate) fn hex_mut(&mut self) -> &mut HexPattern {
        match &mut self.inner {
            PatternInner::Hex(h) => h,
            PatternInner::Square(_) => panic!("not a hex pattern"),
        }
    }
}
