//! Tile state and drawing: Carlson tiles with quarter-turn rotation and
//! mirroring, plus the mirror expansion of the top-left quarter.

use crate::raster::{fill, Clip, Rect};
use crate::{Pt, SS};

/// Mirror flag: reflect the tile across the pattern's vertical axis.
pub(crate) const MIRROR_X: u8 = 1;
/// Mirror flag: reflect the tile across the pattern's horizontal axis.
pub(crate) const MIRROR_Y: u8 = 2;

/// Public snapshot of one tile for GPU renderers: cell position and size in
/// output pixels, motif index, quarter-turn rotation, mirror bits (see
/// `MIRROR_X`/`MIRROR_Y`) and subdivision colour inversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileInstance {
    pub x: usize,
    pub y: usize,
    pub size: usize,
    pub motif: u8,
    pub rot: u8,
    pub mirror: u8,
    pub invert: bool,
}

/// Public snapshot of one hexagonal cell for the GPU renderer. Coordinates and
/// radii are in pattern pixels; `shape_rotation` and `design_rotation` are in
/// 30° steps. `design` is the family index within the shape's catalog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HexTileInstance {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub shape: crate::hex::geometry::HexShape,
    pub design: u8,
    pub shape_rotation: u8,
    pub design_rotation: u8,
    pub mirror: u8,
    pub invert: bool,
    pub depth: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct TileState {
    pub(crate) x: usize,
    pub(crate) y: usize,
    pub(crate) depth: usize,
    /// Index into `CARLSON_MOTIFS` / `Pattern::polys`.
    pub(crate) motif: u8,
    pub(crate) rot: u8,
    /// Reflection applied after the rotation (see [`MIRROR_X`]/[`MIRROR_Y`]):
    /// non-zero only in the mirrored copies of the top-left quarter.
    pub(crate) mirror: u8,
    /// Set when an animation (rotation, mutation or resorption) has changed
    /// this tile; used by `--debug-tiles` to draw the red border.
    pub(crate) changed: bool,
}

impl TileState {
    pub(crate) fn size(&self, base: usize) -> usize {
        base >> self.depth
    }
    pub(crate) fn rect(&self, base: usize) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.size(base),
            h: self.size(base),
        }
    }
}

/// Expand the top-left quarter of the tile list into the full mirrored
/// pattern: mirror into the bottom-left quarter, then mirror the left half
/// horizontally into the right half. The top-left quarter is the source of
/// truth; mirrored copies share its depth, motif and rotation.
pub(crate) fn mirror_quarter(quarter: &[TileState], base: usize, grid: (usize, usize)) -> Vec<TileState> {
    let mut out = Vec::with_capacity(quarter.len() * 4);
    for t in quarter {
        let s = t.size(base);
        let mx = grid.0 - t.x - s;
        let my = grid.1 - t.y - s;
        out.push(*t);
        out.push(TileState {
            x: t.x,
            y: my,
            mirror: t.mirror | MIRROR_Y,
            ..*t
        });
        out.push(TileState {
            x: mx,
            y: t.y,
            mirror: t.mirror | MIRROR_X,
            ..*t
        });
        out.push(TileState {
            x: mx,
            y: my,
            mirror: t.mirror | MIRROR_X | MIRROR_Y,
            ..*t
        });
    }
    out
}

/// Draw one tile: its polygons scaled from unit-square coordinates into the
/// canvas, rotated by `rot` quarter-turns around the tile centre, optionally
/// reflected (`mirror`: [`MIRROR_X`]/[`MIRROR_Y`]) and coloured. `invert`
/// swaps ink and background (the paper's colour swap at each subdivision
/// step).
///
/// Quarter-turns keep the edge connection points (at 1/3 and 2/3 of each
/// edge, met perpendicularly) invariant as a set, so rotated tiles still
/// join seamlessly to their neighbours.
///
/// `mirror` reflects the tile inside its own cell *after* the rotation, so a
/// reflected tile is the exact pixel mirror of the unreflected one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_tile(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    size: usize,
    invert: bool,
    rot: usize,
    mirror: u8,
    fg: u32,
    bg: u32,
    polys: &[(bool, Vec<Pt>)],
    clip: Clip,
) {
    draw_tile_offset(buf, w, h, x0, y0, 0.0, 0.0, size, invert, rot, mirror, fg, bg, polys, clip);
}

/// Like [`draw_tile`], but shifted by `(ox, oy)` output pixels. Used to draw
/// wrapped copies of boundary tiles onto a torus (see `periodic_source`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_tile_offset(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    ox: f64,
    oy: f64,
    size: usize,
    invert: bool,
    rot: usize,
    mirror: u8,
    fg: u32,
    bg: u32,
    polys: &[(bool, Vec<Pt>)],
    clip: Clip,
) {
    let flip_x = mirror & MIRROR_X != 0;
    let flip_y = mirror & MIRROR_Y != 0;
    for &(ink, ref poly) in polys {
        // Ink stays ink unless the tile's colours are swapped.
        let color = if ink == invert { bg } else { fg };
        let scaled: Vec<Pt> = poly
            .iter()
            .map(|&(x, y)| {
                let (ux, uy) = match rot & 3 {
                    1 => (1.0 - y, x),
                    2 => (1.0 - x, 1.0 - y),
                    3 => (y, 1.0 - x),
                    _ => (x, y),
                };
                let ux = if flip_x { 1.0 - ux } else { ux };
                let uy = if flip_y { 1.0 - uy } else { uy };
                (
                    (x0 as f64 + ox + ux * size as f64) * SS as f64,
                    (y0 as f64 + oy + uy * size as f64) * SS as f64,
                )
            })
            .collect();
        fill(buf, w * SS, h * SS, &scaled, color, clip);
    }
}

pub(crate) fn draw_tile_border(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    size: usize,
    color: u32,
    clip: Clip,
) {
    draw_tile_border_at(
        buf,
        w,
        h,
        x0 as isize,
        y0 as isize,
        size,
        color,
        clip,
    );
}

/// Like [`draw_tile_border`], but the tile origin may be outside the canvas
/// (e.g. a wrapped copy on the torus). Coordinates are in output pixels and
/// are clipped to both the canvas and `clip`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_tile_border_at(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: isize,
    y0: isize,
    size: usize,
    color: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;
    let x_start = x0 * SS as isize;
    let y_start = y0 * SS as isize;
    let x_end = x_start + size as isize * SS as isize;
    let y_end = y_start + size as isize * SS as isize;
    let clip_x0 = clip.x0 as isize;
    let clip_y0 = clip.y0 as isize;
    let clip_x1 = (clip.x1 as isize).min(cw as isize);
    let clip_y1 = (clip.y1 as isize).min(ch as isize);
    if x_start >= clip_x1 || y_start >= clip_y1 || x_end <= clip_x0 || y_end <= clip_y0 {
        return;
    }
    let sx = x_start.max(clip_x0).max(0);
    let ex = x_end.min(clip_x1);
    if sx >= ex {
        return;
    }
    let thickness = SS as isize; // 1 output pixel
                                  // top/bottom
    let sx_u = sx as usize;
    let ex_u = ex as usize;
    for t in 0..thickness {
        let yt = y_start + t;
        let yb = y_end - 1 - t;
        if yt >= 0 && yt < ch as isize && yt >= clip_y0 && yt < clip_y1 {
            let row = yt as usize * cw;
            buf[row + sx_u..row + ex_u].fill(color);
        }
        if yb != yt && yb >= 0 && yb < ch as isize && yb >= clip_y0 && yb < clip_y1 {
            let row = yb as usize * cw;
            buf[row + sx_u..row + ex_u].fill(color);
        }
    }
    // left/right
    let ys = y_start.max(clip_y0).max(0);
    let ye = y_end.min(clip_y1);
    for y in ys..ye {
        for t in 0..thickness {
            let xl = x_start + t;
            let xr = x_end - 1 - t;
            if xl >= 0 && xl < cw as isize && xl >= clip_x0 && xl < clip_x1 {
                buf[y as usize * cw + xl as usize] = color;
            }
            if xr != xl && xr >= 0 && xr < cw as isize && xr >= clip_x0 && xr < clip_x1 {
                buf[y as usize * cw + xr as usize] = color;
            }
        }
    }
}
