//! Hexagonal lattice layout: rectangular torus period and top-level cells.

use super::geometry::{HexCell, HexShape, SQRT3_2};
use super::motifs::{design_rotations, family_count};
use crate::rng::Rng;

const SQRT3: f64 = 1.7320508075688772;

/// Geometry of the hexagonal grid for one pattern size.
#[derive(Clone, Copy, Debug)]
pub struct HexLayout {
    /// Nominal hex circumradius in output pixels (`tile_size / 2`).
    pub r: f64,
    /// Number of `3R × √3R` supercell repeats in x and y.
    pub nx: usize,
    pub ny: usize,
    /// Torus period in output pixels.
    pub grid: (usize, usize),
    /// Pixels per normalized shape unit in x and y. Equal to `r` up to the
    /// subpixel rounding that makes the period an integer texture size.
    pub sx: f64,
    pub sy: f64,
}

impl HexLayout {
    /// Build a layout covering at least a `w × h` screen.
    pub fn new(w: usize, h: usize, base: usize) -> Self {
        let r = (base.max(1) as f64 / 2.0).max(0.5);
        let nx = ((w.max(1) as f64) / (3.0 * r)).ceil().max(1.0) as usize;
        let ny = ((h.max(1) as f64) / (SQRT3 * r)).ceil().max(1.0) as usize;
        let grid_w = (3.0 * r * nx as f64).round().max(1.0) as usize;
        let grid_h = (SQRT3 * r * ny as f64).round().max(1.0) as usize;
        let sx = grid_w as f64 / (3.0 * nx as f64);
        let sy = grid_h as f64 / (SQRT3 * ny as f64);
        Self {
            r,
            nx,
            ny,
            grid: (grid_w, grid_h),
            sx,
            sy,
        }
    }

    /// Build an isotropic layout whose periodic grid contains the screen and
    /// whose centre is a hex-lattice centre (used by the mirrored `tri-mirror`
    /// strategy). `nx` and `ny` are even so `(grid_w/2, grid_h/2)` coincides
    /// with a type-A hex centre.
    pub fn new_centred(w: usize, h: usize, base: usize) -> Self {
        let r = (base.max(1) as f64 / 2.0).max(0.5);
        // Leave at least two hex radii of padding on each side so that cells
        // straddling the torus seam are never visible on screen (their
        // symmetry images may not exist on a rectangular torus).
        let mut nx = ((w.max(1) as f64 + 4.0 * r) / (3.0 * r))
            .ceil()
            .max(1.0) as usize;
        let mut ny = ((h.max(1) as f64 + 4.0 * r) / (SQRT3 * r))
            .ceil()
            .max(1.0) as usize;
        if nx % 2 == 1 {
            nx += 1;
        }
        if ny % 2 == 1 {
            ny += 1;
        }
        let grid_w = (3.0 * r * nx as f64).round().max(1.0) as usize;
        let grid_h = (SQRT3 * r * ny as f64).round().max(1.0) as usize;
        Self {
            r,
            nx,
            ny,
            grid: (grid_w.max(w), grid_h.max(h)),
            sx: r,
            sy: r,
        }
    }

    /// Exact lattice centre of a centred layout (type-A hex centre).
    pub fn centred_origin(&self) -> (f64, f64) {
        (
            3.0 * (self.nx / 2) as f64 * self.r,
            SQRT3 * (self.ny / 2) as f64 * self.r,
        )
    }

    /// View offset placing the lattice centre near the screen centre while
    /// keeping the screen inside the torus.
    pub fn centred_view(&self, w: usize, h: usize) -> (usize, usize) {
        let (ox, oy) = self.centred_origin();
        let vx = (ox - w as f64 / 2.0)
            .round()
            .max(0.0)
            .min(self.grid.0.saturating_sub(w) as f64) as usize;
        let vy = (oy - h as f64 / 2.0)
            .round()
            .max(0.0)
            .min(self.grid.1.saturating_sub(h) as f64) as usize;
        (vx, vy)
    }

    /// Number of top-level hexagons in the fundamental domain.
    pub fn top_level_count(&self) -> usize {
        2 * self.nx * self.ny
    }

    /// Top-level hexagons, with design fields left at zero.
    pub fn top_level_cells(&self) -> Vec<HexCell> {
        let mut out = Vec::with_capacity(self.top_level_count());
        for b in 0..self.ny {
            for a in 0..self.nx {
                // Sublattice A: (3a, √3 b) in normalized hex units.
                out.push(self.cell_at(
                    3.0 * a as f64 * self.sx,
                    SQRT3 * b as f64 * self.sy,
                ));
                // Sublattice B: (3a + 1.5, √3 b + √3/2).
                out.push(self.cell_at(
                    (3.0 * a as f64 + 1.5) * self.sx,
                    (SQRT3 * b as f64 + SQRT3_2) * self.sy,
                ));
            }
        }
        out
    }

    fn cell_at(&self, cx: f64, cy: f64) -> HexCell {
        HexCell {
            cx,
            cy,
            rx: self.sx,
            ry: self.sy,
            shape: HexShape::Hex,
            design: 0,
            shape_rotation: 0,
            design_rotation: 0,
            invert: false,
            mirror: 0,
            depth: 0,
            changed: false,
            group: 0,
            parent: None,
            group_size: 0,
        }
    }
}

/// Pick a random allowed design rotation (30° steps) for a shape/design.
pub(crate) fn random_design_rotation(shape: HexShape, design: u8, rng: &mut Rng) -> u8 {
    let rotations = design_rotations(shape, design);
    let idx = (rng.next_u64() as usize) % rotations.len();
    rotations[idx]
}

/// Number of design families for a shape as a `u8` (for deck sizing).
pub fn family_count_u8(shape: HexShape) -> u8 {
    family_count(shape) as u8
}
