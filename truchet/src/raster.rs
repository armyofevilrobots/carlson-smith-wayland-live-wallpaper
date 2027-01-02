//! Low-level raster helpers: rectangles, clipping, scanline polygon filling,
//! supersampled downsampling and shm (Argb8888) conversion.

use crate::SS;

/// A rectangle in output pixels.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

pub(crate) fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

/// Max geometric overhang of a tile's arcs outside its cell is size/3.
/// Add 1px margin for raster/AA safety.
pub(crate) fn overflow_margin(size: usize) -> usize {
    size.div_ceil(3) + 1
}

pub(crate) fn expand_clamped(r: Rect, margin: usize, max_w: usize, max_h: usize) -> Rect {
    let x0 = r.x.saturating_sub(margin);
    let y0 = r.y.saturating_sub(margin);
    let x1 = (r.x + r.w + margin).min(max_w);
    let y1 = (r.y + r.h + margin).min(max_h);
    Rect {
        x: x0,
        y: y0,
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    }
}

pub(crate) fn downsample_rect(buf: &[u32], full_w: usize, rect: Rect, out: &mut [u8]) {
    downsample_rect_from(buf, full_w, (0, 0), full_w, rect, out);
}

/// Downsample a screen-space rect from a supersampled pattern buffer into the
/// shm canvas (`out_w` wide). `buf_w` is the pattern's width in output pixels
/// (it may be larger than the screen) and `origin` is where the screen's
/// top-left pixel sits inside the pattern.
pub(crate) fn downsample_rect_from(
    buf: &[u32],
    buf_w: usize,
    origin: (usize, usize),
    out_w: usize,
    rect: Rect,
    out: &mut [u8],
) {
    let buf_w_ss = buf_w * SS;
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let i = ((y + origin.1) * SS) * buf_w_ss + (x + origin.0) * SS;
            let mut acc = [0u32; 3];
            for p in [
                buf[i],
                buf[i + 1],
                buf[i + buf_w_ss],
                buf[i + buf_w_ss + 1],
            ] {
                acc[0] += p >> 16 & 0xFF;
                acc[1] += p >> 8 & 0xFF;
                acc[2] += p & 0xFF;
            }
            let o = (y * out_w + x) * 4;
            out[o] = (acc[2] / 4) as u8;
            out[o + 1] = (acc[1] / 4) as u8;
            out[o + 2] = (acc[0] / 4) as u8;
            out[o + 3] = 0xFF;
        }
    }
}

pub(crate) fn downsample_full_buf(buf: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    downsample_rect(buf, w, Rect { x: 0, y: 0, w, h }, &mut out);
    out
}

/// Convert an output-resolution `0xAARRGGBB` image to shm Argb8888 bytes.
pub(crate) fn shm_from_u32(buf: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for (i, &c) in buf.iter().enumerate() {
        out[i * 4] = (c & 0xFF) as u8;
        out[i * 4 + 1] = ((c >> 8) & 0xFF) as u8;
        out[i * 4 + 2] = ((c >> 16) & 0xFF) as u8;
        out[i * 4 + 3] = 0xFF;
    }
    out
}

/// Convert a `0xAARRGGBB` image to tightly packed RGBA8 bytes (for GPU
/// texture uploads).
pub(crate) fn rgba_from_u32(buf: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(buf.len() * 4);
    for &c in buf {
        out.extend_from_slice(&[
            ((c >> 16) & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            (c & 0xFF) as u8,
            0xFF,
        ]);
    }
    out
}

/// Convert a `0xAARRGGBB` image to tightly packed BGRA8 bytes, preserving
/// alpha (transparent pixels stay transparent).
pub(crate) fn bgra_from_u32(buf: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(buf.len() * 4);
    for &c in buf {
        out.extend_from_slice(&[
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]);
    }
    out
}

/// Copy an output-resolution region into the shm canvas.
pub(crate) fn copy_shm_region(buf: &[u32], w: usize, rect: Rect, out: &mut [u8]) {
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let c = buf[y * w + x];
            let o = (y * w + x) * 4;
            out[o] = (c & 0xFF) as u8;
            out[o + 1] = ((c >> 8) & 0xFF) as u8;
            out[o + 2] = ((c >> 16) & 0xFF) as u8;
            out[o + 3] = 0xFF;
        }
    }
}


#[derive(Clone, Copy)]
pub(crate) struct Clip {
    pub(crate) x0: usize,
    pub(crate) y0: usize,
    pub(crate) x1: usize, // exclusive
    pub(crate) y1: usize, // exclusive
}

/// Nonzero-winding scanline fill of a polygon into the canvas, clipped to
/// `clip`. Carlson's `Polygon` uses Mathematica's default nonzero winding
/// rule; an even-odd rule "xors" self-overlapping circuit polygons and makes
/// otherwise correct tiles look mangled.
pub(crate) fn fill(buf: &mut [u32], w: usize, h: usize, poly: &[(f64, f64)], color: u32, clip: Clip) {
    fill_rings(buf, w, h, &[poly], color, clip);
}

/// Fill several rings together using one nonzero-winding scan. Rings with
/// opposite orientation to the outer ring cut holes (the reference polygon
/// holes are left transparent in the ink-only overlay).
pub(crate) fn fill_rings(
    buf: &mut [u32],
    w: usize,
    h: usize,
    rings: &[&[(f64, f64)]],
    color: u32,
    clip: Clip,
) {
    let mut ymin = f64::MAX;
    let mut ymax = f64::MIN;
    let mut any = false;
    for ring in rings {
        if ring.len() < 2 {
            continue;
        }
        any = true;
        for &(_, y) in *ring {
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
    }
    if !any {
        return;
    }
    let first = (ymin.floor() as i64).max(clip.y0 as i64).max(0) as i64;
    // Clamp before casting: a polygon entirely above the clip would otherwise
    // wrap to a huge usize and spin the row loop forever.
    let last = (ymax.ceil() as i64).min(clip.y1 as i64).min(h as i64).max(first);
    let (first, last) = (first as usize, last as usize);
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for py in first..last {
        let y = py as f64 + 0.5;
        crossings.clear();
        for ring in rings {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            for i in 0..n {
                let (x1, y1) = ring[i];
                let (x2, y2) = ring[(i + 1) % n];
                // Half-open interval test to hit each vertex once. Record the
                // crossing direction so we can accumulate winding number.
                if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                    let x = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
                    crossings.push((x, if y2 > y1 { 1 } else { -1 }));
                }
            }
        }
        if crossings.len() < 2 {
            continue;
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0i32;
        let mut span_start: Option<f64> = None;
        for &(x, dir) in &crossings {
            let prev = winding;
            winding += dir;
            if prev == 0 && winding != 0 {
                span_start = Some(x);
            } else if prev != 0 && winding == 0 {
                if let Some(s) = span_start.take() {
                    let x0 = (s - 0.5).ceil().max(clip.x0 as f64).max(0.0) as usize;
                    let x1 = (x - 0.5).ceil().min(clip.x1 as f64).min(w as f64) as usize;
                    let row = py * w;
                    for px in x0..x1 {
                        buf[row + px] = color;
                    }
                }
            }
        }
    }
}
