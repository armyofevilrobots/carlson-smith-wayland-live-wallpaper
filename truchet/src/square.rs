//! The square Carlson-Smith pattern engine: tile generation and subdivision,
//! mirrored layouts, dirty-rect repainting, animation and the periodic torus
//! source. Used through the [`crate::Pattern`] facade.

use crate::config::{subdivision_factor, Config};
use crate::motifs::{tile_polygons, CARLSON_MOTIFS};
use crate::raster::{
    copy_shm_region, downsample_rect_from, expand_clamped, overflow_margin, rects_intersect,
    rgba_from_u32, shm_from_u32, Clip, Rect,
};
use crate::rng::{MotifPicker, Rng};
use crate::tiles::{
    draw_tile, draw_tile_border, draw_tile_border_at, draw_tile_offset, mirror_quarter, TileState,
};
use crate::warp::{warp_image, WarpLut, WarpMips, WARP_MIN_INTERVAL};
use crate::{Pt, SS};

pub struct SquarePattern {
    w: usize,
    h: usize,
    pub(crate) cfg: Config,
    /// Complete tile list, including the three mirrored copies of the top-left
    /// quarter for symmetric subdivision strategies (`mirror != 0`).
    pub(crate) tiles: Vec<TileState>,
    /// Polygon sets for all fifteen allowed motifs, indexed by `TileState::motif`.
    pub(crate) polys: Vec<Vec<(bool, Vec<Pt>)>>,
    motif_picker: MotifPicker,
    /// Supersampled pattern over the whole torus grid (`grid` at `SS`).
    buf: Vec<u32>,
    rng: Rng,
    /// Warped mappings: output-resolution warped image of `buf`.
    warped: Option<Vec<u32>>,
    /// Sampling LUT for the warp (output pixel -> source SS pixel).
    pub(crate) warp: Option<WarpLut>,
    /// When the warp was last refreshed (animation updates are throttled).
    last_warp: Option<std::time::Instant>,
    /// Elapsed animation time in seconds (drives per-mapping sinusoidal cycles
    /// and gravity spin on the CPU warp path; the GPU path carries it in its
    /// uniform instead).
    animation_time: f64,
    /// The tile grid's extent (ncx*base, ncy*base): the pattern's true period
    /// for wrapping. The screen may be smaller (the grid is rounded up).
    pub(crate) grid: (usize, usize),
    /// Position of the screen's top-left corner inside the torus grid. Zero
    /// unless the pattern is mirrored, where the grid is centred on the screen
    /// so the mirror axes pass through the screen centre.
    pub(crate) view: (usize, usize),
    /// Pattern-space dirty rects accumulated by tile changes, for incremental
    /// GPU texture uploads. Bounded: collapses to the full grid if it grows.
    torus_dirty: Vec<Rect>,
    /// Whether the supersampled `buf` is maintained (CPU/offline rendering).
    /// GPU-source patterns skip it and render tiles on the GPU instead.
    maintain_buffer: bool,
}

impl SquarePattern {
    /// The tile grid's extent in output pixels (the pattern's torus period).
    pub fn grid(&self) -> (usize, usize) {
        self.grid
    }

    /// Position of the screen's top-left corner inside the torus grid.
    pub fn view(&self) -> (usize, usize) {
        self.view
    }

    /// Cells of tiles changed by animation (rotation, mutation or resorption),
    /// in pattern coordinates. Mirrored copies are included because `tiles`
    /// holds all quadrants for symmetric layouts.
    pub fn changed_tile_rects(&self) -> Vec<Rect> {
        self.tiles
            .iter()
            .filter(|t| t.changed)
            .map(|t| t.rect(self.cfg.base))
            .collect()
    }

    /// Like [`Self::changed_tile_rects`], limited to tiles whose cells
    /// intersect one of `dirty`.
    pub fn changed_tile_rects_in(&self, dirty: &[Rect]) -> Vec<Rect> {
        self.tiles
            .iter()
            .filter(|t| t.changed)
            .map(|t| t.rect(self.cfg.base))
            .filter(|r| {
                dirty.iter().any(|d| {
                    r.x < d.x + d.w && r.x + r.w > d.x && r.y < d.y + d.h && r.y + r.h > d.y
                })
            })
            .collect()
    }

    /// Whether tile changes have been recorded since the last
    /// [`Self::take_torus_dirty`] (used as the GPU tile-render signal).
    pub fn has_pending_tile_changes(&self) -> bool {
        !self.torus_dirty.is_empty()
    }

    /// Take the pattern-space dirty rects accumulated since the last call
    /// (for incremental GPU texture updates).
    pub fn take_torus_dirty(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.torus_dirty)
    }

    /// Full torus source image at `SS` times output resolution, as tightly
    /// packed RGBA8 bytes (width = `grid().0 * 2`, height = `grid().1 * 2`).
    pub fn torus_rgba(&self) -> Vec<u8> {
        rgba_from_u32(&self.periodic_source())
    }

    /// One pattern-space region of the torus source at `SS` times output
    /// resolution, as tightly packed RGBA8 bytes (`rect.w * 2` by `rect.h * 2`),
    /// rendered directly from the tiles (with wrapped copies).
    pub fn torus_rgba_rect(&self, rect: Rect) -> Vec<u8> {
        let (gw, gh) = self.grid;
        let x = rect.x.min(gw);
        let y = rect.y.min(gh);
        let w = rect.w.min(gw - x);
        let h = rect.h.min(gh - y);
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let rect = Rect { x, y, w, h };
        let mut buf = vec![self.cfg.bg; (w * SS) * (h * SS)];
        self.draw_torus_rect(rect, &mut buf);
        rgba_from_u32(&buf)
    }

    /// One pattern-space region copied from the already-rasterized
    /// supersampled torus buffer as tightly packed RGBA8 bytes, without
    /// re-rendering tiles. Used for GPU dirty-rect uploads away from the torus
    /// seam (the buffer is kept up to date by every tile repaint).
    pub fn torus_rgba_from_buffer(&self, rect: Rect) -> Vec<u8> {
        let (gw, gh) = self.grid;
        let x = rect.x.min(gw);
        let y = rect.y.min(gh);
        let w = rect.w.min(gw - x);
        let h = rect.h.min(gh - y);
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let buf_w = gw * SS;
        let out_w = w * SS;
        let out_h = h * SS;
        let mut out = Vec::with_capacity(out_w * out_h * 4);
        for row in 0..out_h {
            let start = (y * SS + row) * buf_w + x * SS;
            for &c in &self.buf[start..start + out_w] {
                out.extend_from_slice(&[
                    ((c >> 16) & 0xFF) as u8,
                    ((c >> 8) & 0xFF) as u8,
                    (c & 0xFF) as u8,
                    0xFF,
                ]);
            }
        }
        out
    }

    /// Whether `rect` is close enough to a torus edge that wrapped overhangs
    /// of tiles from the opposite edge can affect its pixels. Rects that do
    /// not touch a seam can be copied straight from `buf`; seam rects are
    /// rendered from tiles with wrapped copies via [`Self::torus_rgba_rect`].
    pub fn torus_rect_needs_wrap(&self, rect: Rect) -> bool {
        let margin = overflow_margin(self.cfg.base) as isize;
        let (gw, gh) = (self.grid.0 as isize, self.grid.1 as isize);
        let x0 = rect.x as isize;
        let y0 = rect.y as isize;
        let x1 = x0 + rect.w as isize;
        let y1 = y0 + rect.h as isize;
        x0 < margin || y0 < margin || x1 + margin > gw || y1 + margin > gh
    }

    /// Full torus source image at `SS` times output resolution, as tightly
    /// packed BGRA8 bytes (the shm byte order, ready for a `Bgra8Unorm` GPU
    /// texture upload).
    pub fn torus_bgra(&self) -> Vec<u8> {
        let src = self.periodic_source();
        let (gw, gh) = self.grid;
        shm_from_u32(&src, gw * SS, gh * SS)
    }

    /// One pattern-space region of the torus source at `SS` times output
    /// resolution, as tightly packed BGRA8 bytes (rendered from tiles with
    /// wrapped copies).
    pub fn torus_bgra_rect(&self, rect: Rect) -> Vec<u8> {
        let (gw, gh) = self.grid;
        let x = rect.x.min(gw);
        let y = rect.y.min(gh);
        let w = rect.w.min(gw - x);
        let h = rect.h.min(gh - y);
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let rect = Rect { x, y, w, h };
        let mut buf = vec![self.cfg.bg; (w * SS) * (h * SS)];
        self.draw_torus_rect(rect, &mut buf);
        shm_from_u32(&buf, w * SS, h * SS)
    }

    /// Raw view of the supersampled torus buffer in BGRA8 byte order.
    pub fn torus_buffer_bgra(&self) -> &[u8] {
        // `buf` is `Vec<u32>`; on little-endian the memory bytes of an
        // `0xAARRGGBB` value are B, G, R, A, which is exactly the shm/BGRA
        // texture order.
        unsafe {
            std::slice::from_raw_parts(
                self.buf.as_ptr() as *const u8,
                self.buf.len() * std::mem::size_of::<u32>(),
            )
        }
    }

    /// Row stride in bytes of [`Self::torus_buffer_bgra`].
    pub fn torus_buffer_stride(&self) -> usize {
        self.grid.0 * SS * 4
    }

    /// Create a pattern with a time-sourced seed, so every call produces a
    /// different tiling (each launch looks different).
    pub fn new(w: usize, h: usize, cfg: Config) -> Self {
        let seed = crate::rng::time_nonce() ^ ((w as u64) << 32) ^ h as u64;
        Self::new_seeded(w, h, cfg, Rng::new(seed), true)
    }

    /// Create a pattern with an explicit deterministic seed (for reproducible
    /// media and tests).
    pub fn with_seed(w: usize, h: usize, cfg: Config, seed: u64) -> Self {
        Self::new_seeded(w, h, cfg, Rng::from_seed(seed), true)
    }

    /// Create a pattern intended as a GPU source: tile state is generated,
    /// but the CPU supersampled buffer is not allocated or repainted. Use
    /// [`Self::tile_instances`] to render the tiles on the GPU.
    pub fn new_gpu_source(w: usize, h: usize, cfg: Config) -> Self {
        let seed = crate::rng::time_nonce() ^ ((w as u64) << 32) ^ h as u64;
        Self::new_seeded(w, h, cfg, Rng::new(seed), false)
    }

    fn new_seeded(w: usize, h: usize, cfg: Config, mut rng: Rng, maintain_buffer: bool) -> Self {
        let base = cfg.base.max(1);
        let max_passes = (base as f64).log2().floor().max(0.0) as usize;
        let passes = cfg.passes.min(max_passes);
        let polys: Vec<_> = CARLSON_MOTIFS.iter().map(|m| tile_polygons(m)).collect();
        let symmetric = cfg.subdivision_strategy.is_symmetric();

        // Tile grid, rounded up to whole tiles. Mirrored patterns need an
        // even number of tiles in each direction so a tile boundary is the
        // mirror axis, and the grid is centred on the screen so those axes
        // pass through the screen centre.
        let mut ncx = w.div_ceil(base);
        let mut ncy = h.div_ceil(base);
        if symmetric {
            ncx += ncx % 2;
            ncy += ncy % 2;
        }
        let grid = (ncx * base, ncy * base);
        let view = if symmetric {
            ((grid.0 - w) / 2, (grid.1 - h) / 2)
        } else {
            (0, 0)
        };
        let cw = grid.0 * SS;
        let ch = grid.1 * SS;
        let mut buf = if maintain_buffer {
            vec![cfg.bg; cw * ch]
        } else {
            Vec::new()
        };

        let mut motif_picker = MotifPicker::new(cfg.excluded, cfg.excluded_inverse);

        // Mirrored patterns generate the top-left quarter only; the other
        // three quarters are mirror images of it.
        let (qncx, qncy) = if symmetric {
            (ncx / 2, ncy / 2)
        } else {
            (ncx, ncy)
        };
        let mut tiles: Vec<TileState> = Vec::with_capacity(qncx * qncy);
        for gy in 0..qncy {
            for gx in 0..qncx {
                tiles.push(TileState {
                    x: gx * base,
                    y: gy * base,
                    depth: 0,
                    motif: motif_picker.next(&mut rng, false),
                    rot: 0,
                    mirror: 0,
                    changed: false,
                });
            }
        }

        let total_w = grid.0 as f64;
        for round in 0..passes {
            let mut next = Vec::with_capacity(tiles.len());
            for t in &tiles {
                if t.depth == round {
                    let size = base >> round;
                    let center_x = t.x as f64 + size as f64 / 2.0;
                    let center_y = t.y as f64 + size as f64 / 2.0;
                    let factor = subdivision_factor(
                        cfg.subdivision_strategy,
                        center_x - view.0 as f64,
                        center_y - view.1 as f64,
                        total_w,
                        w as f64,
                        h as f64,
                    );
                    let p = (cfg.probability * factor).clamp(0.0, 1.0);
                    if rng.next_f64() < p {
                        let s = base >> (round + 1);
                        if s > 0 {
                            for dy in [0, s] {
                                for dx in [0, s] {
                                    next.push(TileState {
                                        x: t.x + dx,
                                        y: t.y + dy,
                                        depth: round + 1,
                                        motif: motif_picker.next(&mut rng, (round + 1) % 2 == 1),
                                        rot: 0,
                                        mirror: 0,
                                        changed: false,
                                    });
                                }
                            }
                            continue;
                        }
                    }
                }
                next.push(*t);
            }
            tiles = next;
        }

        // Assign random rotations and draw largest-first.
        tiles.sort_by_key(|t| t.depth);
        for t in &mut tiles {
            t.rot = (rng.next_u64() & 3) as u8;
        }
        if symmetric {
            tiles = mirror_quarter(&tiles, base, grid);
        }
        if maintain_buffer {
            let full_clip = if symmetric {
                // Draw the top-left quarter only, then mirror it.
                Clip {
                    x0: 0,
                    y0: 0,
                    x1: (grid.0 / 2) * SS,
                    y1: (grid.1 / 2) * SS,
                }
            } else {
                Clip {
                    x0: 0,
                    y0: 0,
                    x1: cw,
                    y1: ch,
                }
            };
            let mut borders: Vec<(usize, usize, usize)> = Vec::new();
            for t in &tiles {
                if symmetric && t.mirror != 0 {
                    continue;
                }
                draw_tile(
                    &mut buf,
                    grid.0,
                    grid.1,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    t.mirror,
                    cfg.fg,
                    cfg.bg,
                    &polys[t.motif as usize],
                    full_clip,
                );
                if cfg.debug_tiles && t.changed {
                    borders.push((t.x, t.y, t.size(base)));
                }
            }
            // Debug borders go on top of every tile's content.
            for (x, y, size) in borders {
                draw_tile_border(
                    &mut buf,
                    grid.0,
                    grid.1,
                    x,
                    y,
                    size,
                    0xFFFF0000,
                    full_clip,
                );
            }
        }

        let mut app = Self {
            w,
            h,
            cfg: Config {
                base,
                passes,
                ..cfg
            },
            tiles,
            polys,
            motif_picker,
            buf,
            rng,
            warped: None,
            warp: None,
            last_warp: None,
            animation_time: 0.0,
            grid,
            view,
            torus_dirty: Vec::new(),
            maintain_buffer,
        };
        if symmetric && maintain_buffer {
            app.mirror_buffer_rect(Rect {
                x: 0,
                y: 0,
                w: grid.0 / 2,
                h: grid.1 / 2,
            });
        }
        if cfg.mappings.is_warped() {
            app.init_warp();
        }
        app
    }

    /// Whether the pattern is stored as a mirrored top-left quarter.
    fn symmetric(&self) -> bool {
        self.cfg.subdivision_strategy.is_symmetric()
    }

    /// Copy `r` (pattern coordinates, inside the top-left quarter) into its
    /// three mirror images in the pattern buffer.
    fn mirror_buffer_rect(&mut self, r: Rect) {
        let cw = self.grid.0 * SS;
        let ch = self.grid.1 * SS;
        let x0 = r.x * SS;
        let y0 = r.y * SS;
        let x1 = ((r.x + r.w) * SS).min(cw / 2);
        let y1 = ((r.y + r.h) * SS).min(ch / 2);
        for y in y0..y1 {
            let my = ch - 1 - y;
            for x in x0..x1 {
                let mx = cw - 1 - x;
                let c = self.buf[y * cw + x];
                self.buf[y * cw + mx] = c;
                self.buf[my * cw + x] = c;
                self.buf[my * cw + mx] = c;
            }
        }
    }

    /// Create the warp state and draw the first warped image.
    fn init_warp(&mut self) {
        self.warp = Some(WarpLut::new(self.w, self.h, self.grid, self.cfg));
        self.warped = Some(vec![self.cfg.bg; self.w * self.h]);
        self.last_warp = Some(std::time::Instant::now());
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
    }

    pub fn downsample_full(&self) -> Vec<u8> {
        match &self.warped {
            Some(warped) => shm_from_u32(warped, self.w, self.h),
            None => {
                let mut out = vec![0u8; self.w * self.h * 4];
                self.downsample_into(
                    &mut out,
                    Rect {
                        x: 0,
                        y: 0,
                        w: self.w,
                        h: self.h,
                    },
                );
                out
            }
        }
    }

    /// Convert a pattern-space rect to a screen-space dirty rect, clamped to
    /// the screen. None if it is entirely off-screen.
    fn pattern_to_screen(&self, r: Rect) -> Option<Rect> {
        let vx = self.view.0 as isize;
        let vy = self.view.1 as isize;
        let x0 = (r.x as isize - vx).max(0);
        let y0 = (r.y as isize - vy).max(0);
        let x1 = ((r.x + r.w) as isize - vx).min(self.w as isize);
        let y1 = ((r.y + r.h) as isize - vy).min(self.h as isize);
        if x0 >= x1 || y0 >= y1 {
            None
        } else {
            Some(Rect {
                x: x0 as usize,
                y: y0 as usize,
                w: (x1 - x0) as usize,
                h: (y1 - y0) as usize,
            })
        }
    }

    /// The four mirror positions of a top-left tile cell.
    fn orbit_cells(&self, cell: Rect) -> [(usize, usize); 4] {
        let (gw, gh) = self.grid;
        let (x, y, s) = (cell.x, cell.y, cell.w);
        [
            (x, y),
            (x, gh - y - s),
            (gw - x - s, y),
            (gw - x - s, gh - y - s),
        ]
    }

    /// Screen-space dirty rects for a top-left tile's cell and its three
    /// mirror images, each expanded by `margin` and clamped to the screen.
    fn orbit_dirty(&self, cell: Rect, margin: usize) -> Vec<Rect> {
        let (gw, gh) = self.grid;
        let (_, _, s) = (cell.x, cell.y, cell.w);
        let mut out = Vec::with_capacity(4);
        for (tx, ty) in self.orbit_cells(cell) {
            let tr = Rect {
                x: tx,
                y: ty,
                w: s,
                h: s,
            };
            let expanded = expand_clamped(tr, margin, gw, gh);
            if let Some(sr) = self.pattern_to_screen(expanded) {
                out.push(sr);
            }
        }
        out
    }

    /// Top-left-quarter rects whose mirror images cover `r` (pattern coords).
    fn quarter_rects(&self, r: Rect) -> Vec<Rect> {
        let (gw, gh) = self.grid;
        let (hw, hh) = (gw / 2, gh / 2);
        let x0 = r.x.min(gw);
        let y0 = r.y.min(gh);
        let x1 = (r.x + r.w).min(gw);
        let y1 = (r.y + r.h).min(gh);
        let mut out = Vec::with_capacity(4);
        if x0 >= x1 || y0 >= y1 {
            return out;
        }
        for (rx0, rx1, flip_x) in [(x0, x1.min(hw), false), (x0.max(hw), x1, true)] {
            if rx0 >= rx1 {
                continue;
            }
            for (ry0, ry1, flip_y) in [(y0, y1.min(hh), false), (y0.max(hh), y1, true)] {
                if ry0 >= ry1 {
                    continue;
                }
                let qx = if flip_x { gw - rx1 } else { rx0 };
                let qy = if flip_y { gh - ry1 } else { ry0 };
                out.push(Rect {
                    x: qx,
                    y: qy,
                    w: rx1 - rx0,
                    h: ry1 - ry0,
                });
            }
        }
        out
    }

    /// Rebuild the three mirrored copies of the top-left quarter from the
    /// top-left tiles.
    fn rebuild_mirrors(&mut self) {
        let base = self.cfg.base;
        let quarter: Vec<TileState> = self
            .tiles
            .iter()
            .copied()
            .filter(|t| t.mirror == 0)
            .collect();
        self.tiles = mirror_quarter(&quarter, base, self.grid);
        self.tiles.sort_by_key(|t| t.depth);
    }

    /// Pick a random tile index. For mirrored patterns only the top-left
    /// quarter is the source of truth, so pick among its tiles.
    fn pick_tile(&mut self) -> usize {
        if !self.symmetric() {
            return (self.rng.next_u64() as usize) % self.tiles.len();
        }
        let count = self.tiles.iter().filter(|t| t.mirror == 0).count();
        let mut k = (self.rng.next_u64() as usize) % count;
        for (i, t) in self.tiles.iter().enumerate() {
            if t.mirror == 0 {
                if k == 0 {
                    return i;
                }
                k -= 1;
            }
        }
        unreachable!("a mirrored pattern always has a top-left quarter")
    }

    /// Repaint the pattern for a changed tile `cell` (pattern coords),
    /// returning the screen-space dirty rects. The full pattern-space dirty
    /// rects are recorded in `torus_dirty` for GPU source texture updates.
    fn repaint_cell(&mut self, cell: Rect) -> Vec<Rect> {
        let margin = overflow_margin(cell.w);
        let expanded = expand_clamped(cell, margin, self.grid.0, self.grid.1);
        let torus_rects = if self.symmetric() {
            self.orbit_cells(cell)
                .iter()
                .map(|&(tx, ty)| {
                    expand_clamped(
                        Rect {
                            x: tx,
                            y: ty,
                            w: cell.w,
                            h: cell.h,
                        },
                        margin,
                        self.grid.0,
                        self.grid.1,
                    )
                })
                .collect()
        } else {
            vec![expanded]
        };
        self.torus_dirty.extend(torus_rects);
        if self.torus_dirty.len() > 32 {
            self.torus_dirty.clear();
            self.torus_dirty.push(Rect {
                x: 0,
                y: 0,
                w: self.grid.0,
                h: self.grid.1,
            });
        }
        if !self.maintain_buffer {
            // GPU-source patterns render from `tiles`; only `torus_dirty`
            // (used as a change signal) matters here.
            return Vec::new();
        }
        if self.symmetric() {
            for r in self.quarter_rects(expanded) {
                self.repaint_quarter(r);
            }
            self.orbit_dirty(cell, margin)
        } else {
            // Update the full pattern-space region (including any off-screen
            // part of the grid) so GPU uploads from `buf` are complete.
            self.repaint_pattern(expanded);
            self.pattern_to_screen(expanded).into_iter().collect()
        }
    }

    /// Snapshot of every tile (in draw order: largest/depth 0 first) for GPU
    /// tile rendering. The `invert` flag is the subdivision parity.
    pub fn tile_instances(&self) -> Vec<crate::tiles::TileInstance> {
        let base = self.cfg.base;
        self.tiles
            .iter()
            .map(|t| crate::tiles::TileInstance {
                x: t.x,
                y: t.y,
                size: t.size(base),
                motif: t.motif,
                rot: t.rot,
                mirror: t.mirror,
                invert: t.depth & 1 == 1,
            })
            .collect()
    }

    /// Redraw a pattern-space rect from all tiles (non-mirrored patterns).
    fn repaint_pattern(&mut self, rect: Rect) {
        let base = self.cfg.base;
        let gw = self.grid.0;
        let gh = self.grid.1;
        let cw = gw * SS;
        let ch = gh * SS;
        // Clear dirty rect to background in supersampled buffer.
        let x0 = (rect.x * SS).min(cw);
        let y0 = (rect.y * SS).min(ch);
        let x1 = ((rect.x + rect.w) * SS).min(cw);
        let y1 = ((rect.y + rect.h) * SS).min(ch);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy * cw;
            for xx in x0..x1 {
                self.buf[row + xx] = self.cfg.bg;
            }
        }
        let clip = Clip {
            x0,
            y0,
            x1,
            y1,
        };
        // Redraw intersecting tiles in depth order (largest first).
        // Tile arcs intentionally overhang the tile cell (up to size/3), so
        // include a tile when its overhang bounds intersect the dirty rect.
        // Clip drawing to the dirty rect so a redrawn neighbor doesn't overwrite
        // tiles outside this region (which would erase their on-top overhangs).
        let mut borders: Vec<(usize, usize, usize)> = Vec::new();
        for t in &self.tiles {
            let tr = expand_clamped(t.rect(base), overflow_margin(t.size(base)), gw, gh);
            if rects_intersect(tr, rect) {
                draw_tile(
                    &mut self.buf,
                    gw,
                    gh,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    t.mirror,
                    self.cfg.fg,
                    self.cfg.bg,
                    &self.polys[t.motif as usize],
                    clip,
                );
                if self.cfg.debug_tiles && t.changed {
                    borders.push((t.x, t.y, t.size(base)));
                }
            }
        }
        // Debug borders go on top of every tile's content.
        for (x, y, size) in borders {
            draw_tile_border(
                &mut self.buf,
                gw,
                gh,
                x,
                y,
                size,
                0xFFFF0000,
                clip,
            );
        }
    }

    /// Redraw a top-left-quarter rect from the top-left tiles, then mirror it
    /// into the other three quadrants.
    fn repaint_quarter(&mut self, r: Rect) {
        let base = self.cfg.base;
        let gw = self.grid.0;
        let gh = self.grid.1;
        let cw = gw * SS;
        let ch = gh * SS;
        let x0 = (r.x * SS).min(cw / 2);
        let y0 = (r.y * SS).min(ch / 2);
        let x1 = ((r.x + r.w) * SS).min(cw / 2);
        let y1 = ((r.y + r.h) * SS).min(ch / 2);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy * cw;
            for xx in x0..x1 {
                self.buf[row + xx] = self.cfg.bg;
            }
        }
        let clip = Clip {
            x0,
            y0,
            x1,
            y1,
        };
        let region = Rect {
            x: x0 / SS,
            y: y0 / SS,
            w: (x1 - x0) / SS,
            h: (y1 - y0) / SS,
        };
        let mut borders: Vec<(usize, usize, usize)> = Vec::new();
        for t in &self.tiles {
            if t.mirror != 0 {
                continue;
            }
            let tr = expand_clamped(t.rect(base), overflow_margin(t.size(base)), gw, gh);
            if rects_intersect(tr, region) {
                draw_tile(
                    &mut self.buf,
                    gw,
                    gh,
                    t.x,
                    t.y,
                    t.size(base),
                    t.depth & 1 == 1,
                    t.rot as usize,
                    0,
                    self.cfg.fg,
                    self.cfg.bg,
                    &self.polys[t.motif as usize],
                    clip,
                );
                if self.cfg.debug_tiles && t.changed {
                    borders.push((t.x, t.y, t.size(base)));
                }
            }
        }
        // Debug borders go on top of every tile's content (then get mirrored
        // with the rest of the top-left quarter).
        for (x, y, size) in borders {
            draw_tile_border(
                &mut self.buf,
                gw,
                gh,
                x,
                y,
                size,
                0xFFFF0000,
                clip,
            );
        }
        self.mirror_buffer_rect(region);
    }

    /// Rotate `n` random tiles by 90 degrees and return the dirty rects (canvas coords).
    pub fn rotate(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::with_capacity(n);
        let base = self.cfg.base;
        for _ in 0..n {
            let idx = self.pick_tile();
            self.tiles[idx].rot = (self.tiles[idx].rot + 1) & 3;
            self.tiles[idx].changed = true;
            let cell = self.tiles[idx].rect(base);
            if self.symmetric() {
                // The mirrored tiles share the top-left tile's rotation.
                self.rebuild_mirrors();
            }
            rects.extend(self.repaint_cell(cell));
        }
        self.warped_dirty(rects)
    }

    /// Replace `count` random tiles with a random *different* motif from the
    /// allowed set. Unlike resorption, tiles keep their position and size;
    /// only the tile shape changes.
    pub fn mutate(&mut self, count: usize) -> Vec<Rect> {
        if count == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let base = self.cfg.base;
        let mut rects: Vec<Rect> = Vec::with_capacity(count);
        for _ in 0..count {
            let idx = self.pick_tile();
            let current = self.tiles[idx].motif;
            let invert = self.tiles[idx].depth % 2 == 1;
            let next = self.motif_picker.random_other(&mut self.rng, current, invert);
            if next == current {
                continue;
            }
            self.tiles[idx].motif = next;
            self.tiles[idx].changed = true;
            let cell = self.tiles[idx].rect(base);
            if self.symmetric() {
                // The mirrored tiles share the top-left tile's motif.
                self.rebuild_mirrors();
            }
            rects.extend(self.repaint_cell(cell));
        }
        self.warped_dirty(rects)
    }

    /// Resorb `n` random tiles: subdivide or join based on the same
    /// subdivision-strategy/probability rule as initial generation.
    pub fn resorb(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.tiles.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<Rect> = Vec::new();
        let base = self.cfg.base;
        let max_depth = self.cfg.passes;
        let total_w = self.grid.0 as f64;
        let symmetric = self.symmetric();

        for _ in 0..n {
            if symmetric {
                // Work on the top-left quarter only: the rest is rebuilt from it.
                self.tiles.retain(|t| t.mirror == 0);
            }
            if self.tiles.is_empty() {
                break;
            }
            let idx = (self.rng.next_u64() as usize) % self.tiles.len();
            let t = self.tiles[idx];
            let size = t.size(base);
            let center_x = t.x as f64 + size as f64 / 2.0 - self.view.0 as f64;
            let center_y = t.y as f64 + size as f64 / 2.0 - self.view.1 as f64;
            let factor = subdivision_factor(
                self.cfg.subdivision_strategy,
                center_x,
                center_y,
                total_w,
                self.w as f64,
                self.h as f64,
            );
            let p = (self.cfg.probability * factor).clamp(0.0, 1.0);
            let roll = self.rng.next_f64();

            let changed: Option<Rect> = if roll < p {
                // Subdivide (only if not smaller than min size / beyond max depth).
                if t.depth >= max_depth {
                    None
                } else {
                    let child_depth = t.depth + 1;
                    let s = base >> child_depth;
                    if s == 0 {
                        None
                    } else {
                        let old = self.tiles.swap_remove(idx);
                        for dy in [0, s] {
                            for dx in [0, s] {
                                self.tiles.push(TileState {
                                    x: old.x + dx,
                                    y: old.y + dy,
                                    depth: child_depth,
                                    motif: self.motif_picker.next(
                                        &mut self.rng,
                                        child_depth % 2 == 1,
                                    ),
                                    rot: (self.rng.next_u64() & 3) as u8,
                                    mirror: 0,
                                    changed: true,
                                });
                            }
                        }
                        self.tiles.sort_by_key(|tt| tt.depth);
                        Some(old.rect(base))
                    }
                }
            } else {
                // Join with the 3 siblings it was previously subdivided from.
                if t.depth == 0 {
                    None
                } else {
                    let parent_depth = t.depth - 1;
                    let parent_size = base >> parent_depth;
                    let px = (t.x / parent_size) * parent_size;
                    let py = (t.y / parent_size) * parent_size;
                    let s = base >> t.depth; // child size

                    // Find the exact 4 sibling quadrants.
                    let mut siblings: Vec<usize> = Vec::with_capacity(4);
                    for (i, tt) in self.tiles.iter().enumerate() {
                        if tt.depth == t.depth
                            && (tt.x == px || tt.x == px + s)
                            && (tt.y == py || tt.y == py + s)
                        {
                            siblings.push(i);
                        }
                    }
                    if siblings.len() != 4 {
                        None
                    } else {
                        let mut found = [false; 4];
                        for &si in &siblings {
                            let tt = self.tiles[si];
                            let qx = if tt.x == px { 0usize } else { 1usize };
                            let qy = if tt.y == py { 0usize } else { 1usize };
                            found[qy * 2 + qx] = true;
                        }
                        if !found.iter().all(|&v| v) {
                            None
                        } else {
                            // Remove siblings (descending) so indices remain valid.
                            siblings.sort_unstable();
                            siblings.dedup();
                            for &si in siblings.iter().rev() {
                                self.tiles.remove(si);
                            }
                            let new_tile = TileState {
                                x: px,
                                y: py,
                                depth: parent_depth,
                                motif: self.motif_picker.next(
                                    &mut self.rng,
                                    parent_depth % 2 == 1,
                                ),
                                rot: (self.rng.next_u64() & 3) as u8,
                                mirror: 0,
                                changed: true,
                            };
                            let cell = new_tile.rect(base);
                            self.tiles.push(new_tile);
                            self.tiles.sort_by_key(|tt| tt.depth);
                            Some(cell)
                        }
                    }
                }
            };
            if let Some(cell) = changed {
                if symmetric {
                    self.rebuild_mirrors();
                }
                rects.extend(self.repaint_cell(cell));
            }
        }
        if symmetric && self.tiles.iter().all(|t| t.mirror == 0) {
            self.rebuild_mirrors();
        }
        self.warped_dirty(rects)
    }

    pub fn downsample_into(&self, canvas: &mut [u8], rect: Rect) {
        let rect = Rect {
            x: rect.x.min(self.w),
            y: rect.y.min(self.h),
            w: rect.w.min(self.w.saturating_sub(rect.x.min(self.w))),
            h: rect.h.min(self.h.saturating_sub(rect.y.min(self.h))),
        };
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        match &self.warped {
            // The warped image is already at output resolution.
            Some(warped) => copy_shm_region(warped, self.w, rect, canvas),
            None => downsample_rect_from(&self.buf, self.grid.0, self.view, self.w, rect, canvas),
        }
    }

    /// Dirty rects to report after an animation tick. Linear mapping: the
    /// source rects themselves. Under the warp, source rects are meaningless,
    /// so report the throttled full-warp rect instead.
    fn warped_dirty(&mut self, rects: Vec<Rect>) -> Vec<Rect> {
        if self.warped.is_none() {
            return rects;
        }
        self.refresh_warp_if_due().into_iter().collect()
    }

    /// Render the tiles onto a torus: boundary tiles are also drawn at their
    /// wrapped positions so their wings complete across the pattern edges.
    /// This is the warp source; sampling it with wrapping is then continuous.
    pub(crate) fn periodic_source(&self) -> Vec<u32> {
        let (gw, gh) = self.grid;
        let (cw, ch) = (gw * SS, gh * SS);
        let mut buf = vec![self.cfg.bg; cw * ch];
        // Split the canvas into disjoint row bands and draw every tile that
        // reaches a band, clipped to it. The bands partition the canvas, so the
        // result is exactly a full torus render (same tiles, same depth order),
        // just parallelised.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8);
        // Bands are whole output rows (draw_tile works in output units).
        let band_rows = gh.div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (i, chunk) in buf.chunks_mut(band_rows * SS * cw).enumerate() {
                let y0 = i * band_rows;
                let rows = chunk.len() / (cw * SS);
                let rect = Rect { x: 0, y: y0, w: gw, h: rows };
                scope.spawn(move || self.draw_torus_rect(rect, chunk));
            }
        });
        buf
    }

    /// Draw all tiles (with wrapped copies) that reach `rect` (pattern
    /// coordinates) into `out`, the supersampled `(rect.w*SS) x (rect.h*SS)`
    /// region.
    fn draw_torus_rect(&self, rect: Rect, out: &mut [u32]) {
        let (gw, gh) = self.grid;
        let base = self.cfg.base;
        let (wi, hi) = (gw as isize, gh as isize);
        let clip = Clip { x0: 0, y0: 0, x1: rect.w * SS, y1: rect.h * SS };

        // Does the tile, drawn at `(ox, oy)`, reach the rect? Use the
        // *unclamped* extent: a wrapped copy straddles the canvas edge, and
        // clamping would hide the part that lands on the other side.
        let reaches = |r: Rect, m: usize, ox: isize, oy: isize| {
            let x0 = r.x as isize - m as isize + ox;
            let y0 = r.y as isize - m as isize + oy;
            let x1 = r.x as isize + r.w as isize + m as isize + ox;
            let y1 = r.y as isize + r.h as isize + m as isize + oy;
            x0 < (rect.x + rect.w) as isize
                && x1 > rect.x as isize
                && y0 < (rect.y + rect.h) as isize
                && y1 > rect.y as isize
        };

        let mut borders: Vec<(isize, isize, usize)> = Vec::new();
        for t in &self.tiles {
            let r = t.rect(base);
            let m = overflow_margin(r.w);
            let mut xs: Vec<isize> = vec![0];
            if r.x < m {
                xs.push(wi);
            }
            if r.x + r.w + m > gw {
                xs.push(-wi);
            }
            let mut ys: Vec<isize> = vec![0];
            if r.y < m {
                ys.push(hi);
            }
            if r.y + r.h + m > gh {
                ys.push(-hi);
            }
            for &ox in &xs {
                for &oy in &ys {
                    if !reaches(r, m, ox, oy) {
                        continue;
                    }
                    draw_tile_offset(
                        out,
                        rect.w,
                        rect.h,
                        t.x,
                        t.y,
                        ox as f64 - rect.x as f64,
                        oy as f64 - rect.y as f64,
                        t.size(base),
                        t.depth & 1 == 1,
                        t.rot as usize,
                        t.mirror,
                        self.cfg.fg,
                        self.cfg.bg,
                        &self.polys[t.motif as usize],
                        clip,
                    );
                    if self.cfg.debug_tiles && t.changed {
                        borders.push((
                            t.x as isize + ox - rect.x as isize,
                            t.y as isize + oy - rect.y as isize,
                            t.size(base),
                        ));
                    }
                }
            }
        }
        // Debug borders go on top of every tile's content.
        for (x, y, size) in borders {
            draw_tile_border_at(
                out,
                rect.w,
                rect.h,
                x,
                y,
                size,
                0xFFFF0000,
                clip,
            );
        }
    }

    /// Set the elapsed animation time in seconds (drives each sinusoidal
    /// mapping's cycle and each gravity field's spin). For CPU warped patterns
    /// this rebuilds the sampling LUT and refreshes the warped image
    /// immediately; GPU-rendered patterns keep a linear source and receive the
    /// time through their uniform instead (so this only stores the value).
    pub fn set_animation_time(&mut self, animation_time: f64) {
        if self.animation_time == animation_time {
            return;
        }
        self.animation_time = animation_time;
        if self.warp.is_some() && self.cfg.mappings.is_warped() {
            self.warp = Some(WarpLut::new_with_animation(
                self.w,
                self.h,
                self.grid,
                self.cfg,
                animation_time,
            ));
            let _ = self.refresh_warp_now();
        }
    }

    /// Force an immediate warp refresh (ignoring the animation throttle) and
    /// return the full-canvas dirty rect. Used by offline renderers that need
    /// every captured frame to reflect the current tiles.
    pub fn refresh_warp_now(&mut self) -> Option<Rect> {
        self.warp.as_ref()?;
        self.warped.as_ref()?;
        self.last_warp = Some(std::time::Instant::now());
        // Build the source outside the borrow of `warped`.
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
        Some(Rect { x: 0, y: 0, w: self.w, h: self.h })
    }

    /// Refresh the warp if the throttle interval elapsed. Returns the
    /// full-canvas dirty rect when it did.
    fn refresh_warp_if_due(&mut self) -> Option<Rect> {
        if let Some(last) = self.last_warp {
            if last.elapsed() < WARP_MIN_INTERVAL {
                return None;
            }
        }
        self.refresh_warp_now()
    }
}

