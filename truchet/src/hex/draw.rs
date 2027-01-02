//! Raster drawing of hexagonal cells into the supersampled pattern buffer.

use super::geometry::{design_point, shape_polygon, HexCell};
use super::motifs::polygons;
use crate::raster::{fill, Clip};
use crate::{Pt, SS};

fn to_buf(p: Pt, ox: f64, oy: f64) -> Pt {
    ((p.0 + ox) * SS as f64, (p.1 + oy) * SS as f64)
}

/// Draw one hex/diamond/triangle cell: fill the cell shape with the tile
/// background, then draw the design ink (or its inverse) on top. Interior
/// rings of design polygons are painted with the background colour so the
/// cell remains opaque over its parent.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_cell(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cell: &HexCell,
    ox: f64,
    oy: f64,
    fg: u32,
    bg: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;

    let shape_poly: Vec<Pt> = shape_polygon(cell)
        .into_iter()
        .map(|p| to_buf(p, ox, oy))
        .collect();
    fill(buf, cw, ch, &shape_poly, bg, clip);
    draw_design(buf, w, h, cell, ox, oy, fg, bg, clip);
}

/// Draw only the design ink (no shape background). Used by the motif atlas
/// builder and by tests.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_design(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cell: &HexCell,
    ox: f64,
    oy: f64,
    fg: u32,
    bg: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;
    for poly in polygons(cell.shape, cell.design, cell.invert) {
        let exterior: Vec<Pt> = poly
            .exterior
            .iter()
            .map(|&p| to_buf(design_point(cell, p), ox, oy))
            .collect();
        fill(buf, cw, ch, &exterior, fg, clip);
        for hole in poly.holes {
            let ring: Vec<Pt> = hole
                .iter()
                .map(|&p| to_buf(design_point(cell, p), ox, oy))
                .collect();
            fill(buf, cw, ch, &ring, bg, clip);
        }
    }
}

/// Draw a 1-output-pixel (SS texel) rectangular outline, clipped to `clip`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_rect_border(
    buf: &mut [u32],
    w: usize,
    h: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    color: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;
    let bx0 = (x0 * SS as f64).round() as isize;
    let by0 = (y0 * SS as f64).round() as isize;
    let bx1 = (x1 * SS as f64).round() as isize;
    let by1 = (y1 * SS as f64).round() as isize;
    if bx1 <= bx0 || by1 <= by0 {
        return;
    }
    let thickness = SS as isize;
    let clip_x0 = clip.x0 as isize;
    let clip_y0 = clip.y0 as isize;
    let clip_x1 = (clip.x1 as isize).min(cw as isize);
    let clip_y1 = (clip.y1 as isize).min(ch as isize);

    // Top and bottom edges.
    let sx = bx0.max(clip_x0).max(0);
    let ex = bx1.min(clip_x1);
    if sx < ex {
        for t in 0..thickness {
            for y in [by0 + t, by1 - 1 - t] {
                if y >= 0 && y < ch as isize && y >= clip_y0 && y < clip_y1 {
                    let row = y as usize * cw;
                    buf[row + sx as usize..row + ex as usize].fill(color);
                }
            }
        }
    }
    // Left and right edges.
    let sy = by0.max(clip_y0).max(0);
    let ey = by1.min(clip_y1);
    if sy < ey {
        for y in sy..ey {
            let row = y as usize * cw;
            for t in 0..thickness {
                for x in [bx0 + t, bx1 - 1 - t] {
                    if x >= 0 && x < cw as isize && x >= clip_x0 && x < clip_x1 {
                        buf[row + x as usize] = color;
                    }
                }
            }
        }
    }
}
