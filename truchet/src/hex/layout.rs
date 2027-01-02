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
