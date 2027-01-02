//! Raster drawing of hexagonal cells into the supersampled pattern buffer.

use super::geometry::{design_point, HexCell};
use super::motifs::polygons;
use crate::raster::{fill, fill_rings, Clip};
use crate::{Pt, SS};

fn to_buf(p: Pt, ox: f64, oy: f64) -> Pt {
    ((p.0 + ox) * SS as f64, (p.1 + oy) * SS as f64)
}

/// Draw one hex/diamond/triangle cell's design ink (or its inverse) in
/// `fg`. Holes in a design are left transparent, like the reference vector
/// output, so the background or an underlying tile's ink shows through.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_cell(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cell: &HexCell,
    ox: f64,
    oy: f64,
    fg: u32,
    clip: Clip,
) {
    draw_design(buf, w, h, cell, ox, oy, fg, clip);
}

fn signed_area(poly: &[Pt]) -> f64 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (x1, y1) = poly[i];
        let (x2, y2) = poly[(i + 1) % poly.len()];
        a += x1 * y2 - x2 * y1;
    }
    a / 2.0
}

/// Draw only the design ink (no shape background). Used by the motif atlas
/// builder and by tests. Polygon holes are cut out of the ink with a nonzero
/// winding fill so they stay transparent over underlying tile ink.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_design(
    buf: &mut [u32],
    w: usize,
    h: usize,
    cell: &HexCell,
    ox: f64,
    oy: f64,
    fg: u32,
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
        let ext_sign = signed_area(&exterior).signum();
        let mut rings: Vec<Vec<Pt>> = Vec::with_capacity(1 + poly.holes.len());
        rings.push(exterior);
        for hole in poly.holes {
            let mut ring: Vec<Pt> = hole
                .iter()
                .map(|&p| to_buf(design_point(cell, p), ox, oy))
                .collect();
            if ring.len() >= 3 && ext_sign != 0.0 && signed_area(&ring).signum() == ext_sign {
                ring.reverse();
            }
            rings.push(ring);
        }
        let refs: Vec<&[Pt]> = rings.iter().map(|r| r.as_slice()).collect();
        fill_rings(buf, cw, ch, &refs, fg, clip);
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

/// Draw a 1-output-pixel outline around a polygon (points in output pixel
/// coordinates, offset by `(ox, oy)`), clipped to `clip`. Used by the
/// "Outline hex tiles" debug option to show each cell's notional boundary.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_polygon_border(
    buf: &mut [u32],
    w: usize,
    h: usize,
    poly: &[Pt],
    ox: f64,
    oy: f64,
    color: u32,
    clip: Clip,
) {
    let cw = w * SS;
    let ch = h * SS;
    let n = poly.len();
    if n < 2 {
        return;
    }
    let half = 0.5_f64; // half an output pixel
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let ax = a.0 + ox;
        let ay = a.1 + oy;
        let bx = b.0 + ox;
        let by = b.1 + oy;
        let dx = bx - ax;
        let dy = by - ay;
        let len = dx.hypot(dy);
        if len < 1e-9 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let nx = -uy * half;
        let ny = ux * half;
        // Extend the segment by half a pixel so adjacent edges meet cleanly.
        let p0x = ax - ux * half;
        let p0y = ay - uy * half;
        let p1x = bx + ux * half;
        let p1y = by + uy * half;
        let quad = [
            ((p0x + nx) * SS as f64, (p0y + ny) * SS as f64),
            ((p1x + nx) * SS as f64, (p1y + ny) * SS as f64),
            ((p1x - nx) * SS as f64, (p1y - ny) * SS as f64),
            ((p0x - nx) * SS as f64, (p0y - ny) * SS as f64),
        ];
        fill(buf, cw, ch, &quad, color, clip);
    }
}
