//! The hexagonal Carlson-Smith [`HexPattern`] engine: lattice generation,
//! mixed-shape decomposition, animation, dirty-rect repainting and the
//! periodic torus source.

use std::collections::HashMap;
use std::time::Instant;

use crate::config::{clamp_tri_mirror_radius, subdivision_factor, Config, SubdivisionStrategy};
use crate::hex::decorations::DecorationSet;
use crate::hex::draw::{draw_design, draw_polygon_border, draw_rect_border};
use crate::hex::geometry::{
    child_cells, decomposition_fits, decompositions, shape_points_inset, shape_polygon, HexCell,
    HexShape, OVERFLOW_SCALE,
};
use crate::hex::layout::{random_design_rotation, HexLayout};
use crate::hex::motifs::family_count;
use crate::hex::symmetry::{
    forward_angle, inverse_angle, mirror_bit, TriMirrorSymmetry,
};
use crate::raster::{
    copy_shm_region, downsample_rect_from, rgba_from_u32, shm_from_u32, Clip, Rect,
};
use crate::rng::Rng;
use crate::tiles::HexTileInstance;
use crate::warp::{warp_image, WarpLut, WarpMips, WARP_MIN_INTERVAL};
use crate::SS;

/// Shuffled deck of allowed design family indices for one shape/polarity.
struct DesignDeck {
    allowed: Vec<u8>,
    deck: Vec<u8>,
    pos: usize,
}

impl DesignDeck {
    fn new(allowed: Vec<u8>) -> Self {
        Self {
            allowed,
            deck: Vec::new(),
            pos: 0,
        }
    }

    fn next(&mut self, rng: &mut Rng) -> u8 {
        if self.pos >= self.deck.len() {
            self.deck = self.allowed.clone();
            for i in (1..self.deck.len()).rev() {
                let j = (rng.next_u64() as usize) % (i + 1);
                self.deck.swap(i, j);
            }
            self.pos = 0;
        }
        let v = self.deck[self.pos];
        self.pos += 1;
        v
    }

    fn random_other(&self, rng: &mut Rng, current: u8) -> u8 {
        let choices: Vec<u8> = self
            .allowed
            .iter()
            .copied()
            .filter(|&v| v != current)
            .collect();
        if choices.is_empty() {
            return current;
        }
        let idx = (rng.next_u64() as usize) % choices.len();
        choices[idx]
    }
}

/// Separate design decks for regular and inverted cells of each shape.
struct DesignDecks {
    /// `[invert as usize][shape as usize]`
    decks: [[DesignDeck; 3]; 2],
}

impl DesignDecks {
    fn new(cfg: &Config) -> Self {
        let build = |shape: HexShape, invert: bool| {
            let mask = if invert {
                cfg.hex_excluded_inverse
            } else {
                cfg.hex_excluded
            };
            let mut allowed: Vec<u8> = (0..family_count(shape) as u8)
                .filter(|&d| {
                    let global = crate::hex::motifs::global_family(shape, d);
                    mask & (1u16 << global) == 0
                })
                .collect();
            // If every family of one shape was excluded, keep that shape's
            // catalog available rather than leaving cells without a motif.
            if allowed.is_empty() {
                allowed = (0..family_count(shape) as u8).collect();
            }
            DesignDeck::new(allowed)
        };
        Self {
            decks: [
                [
                    build(HexShape::Hex, false),
                    build(HexShape::Diamond, false),
                    build(HexShape::Triangle, false),
                ],
                [
                    build(HexShape::Hex, true),
                    build(HexShape::Diamond, true),
                    build(HexShape::Triangle, true),
                ],
            ],
        }
    }

    fn next(&mut self, shape: HexShape, invert: bool, rng: &mut Rng) -> u8 {
        self.decks[usize::from(invert)][shape as usize].next(rng)
    }

    fn random_other(
        &self,
        shape: HexShape,
        invert: bool,
        rng: &mut Rng,
        current: u8,
    ) -> u8 {
        self.decks[usize::from(invert)][shape as usize].random_other(rng, current)
    }
}

pub struct HexPattern {
    w: usize,
    h: usize,
    pub(crate) cfg: Config,
    pub(crate) layout: HexLayout,
    pub(crate) cells: Vec<HexCell>,
    decks: DesignDecks,
    buf: Vec<u32>,
    rng: Rng,
    warped: Option<Vec<u32>>,
    pub(crate) warp: Option<WarpLut>,
    last_warp: Option<Instant>,
    animation_time: f64,
    grid: (usize, usize),
    view: (usize, usize),
    torus_dirty: Vec<Rect>,
    maintain_buffer: bool,
    next_group: u64,
    /// Present only for the `tri-mirror` subdivision strategy.
    symmetry: Option<TriMirrorSymmetry>,
}

impl HexPattern {
    pub fn new(w: usize, h: usize, cfg: Config) -> Self {
        let seed = crate::rng::time_nonce() ^ ((w as u64) << 32) ^ h as u64;
        Self::new_seeded(w, h, cfg, Rng::new(seed), true)
    }

    pub fn with_seed(w: usize, h: usize, cfg: Config, seed: u64) -> Self {
        Self::new_seeded(w, h, cfg, Rng::from_seed(seed), true)
    }

    pub fn new_gpu_source(w: usize, h: usize, cfg: Config) -> Self {
        let seed = crate::rng::time_nonce() ^ ((w as u64) << 32) ^ h as u64;
        Self::new_seeded(w, h, cfg, Rng::new(seed), false)
    }

    fn new_seeded(w: usize, h: usize, cfg: Config, mut rng: Rng, maintain_buffer: bool) -> Self {
        let base = cfg.base.max(1);
        let is_tri_mirror = cfg.tiling.is_hexagonal()
            && matches!(
                cfg.subdivision_strategy,
                SubdivisionStrategy::TriMirror | SubdivisionStrategy::TriMirrorRadius
            );
        let layout = if is_tri_mirror {
            HexLayout::new_centred(w, h, base)
        } else {
            HexLayout::new(w, h, base)
        };
        let grid = layout.grid;
        let view = if is_tri_mirror {
            layout.centred_view(w, h)
        } else {
            (0usize, 0usize)
        };
        let symmetry = if is_tri_mirror {
            let (ox, oy) = layout.centred_origin();
            Some(TriMirrorSymmetry {
                center: (ox, oy),
                radius: w as f64 / 2.0,
            })
        } else {
            None
        };
        let mut decks = DesignDecks::new(&cfg);
        let mut cells = layout.top_level_cells();
        match &symmetry {
            Some(sym) => assign_designs_symmetric(&mut cells, &mut decks, &mut rng, sym, grid),
            None => {
                for cell in &mut cells {
                    assign_design(cell, &mut decks, &mut rng);
                }
            }
        }

        let passes = cfg.passes.min(6);
        let cfg = Config { passes, ..cfg };
        let mut next_group: u64 = 1;
        let mut decos = DecorationSet::new(grid);
        for cell in &cells {
            decos.add_cell(cell);
        }
        for round in 0..passes {
            let mut next = Vec::with_capacity(cells.len());
            if let Some(sym) = symmetry {
                // Group this round's cells into symmetry orbits under the
                // TriMirror hexagon. Every cell in an orbit makes the same
                // decomposition decision and gets a transformed motif.
                let mut orbit_indices: Vec<Vec<usize>> = Vec::new();
                let mut orbit_map: HashMap<(i64, i64, u8, usize), usize> = HashMap::new();
                for (i, cell) in cells.iter().enumerate() {
                    if cell.depth != round {
                        continue;
                    }
                    let key = orbit_key(cell, &sym, grid);
                    let idx = *orbit_map.entry(key).or_insert_with(|| {
                        orbit_indices.push(Vec::new());
                        orbit_indices.len() - 1
                    });
                    orbit_indices[idx].push(i);
                }
                for cell in &cells {
                    if cell.depth != round {
                        next.push(*cell);
                    }
                }
                for members in orbit_indices {
                    let first = cells[members[0]];
                    // The plain tri-mirror strategy is masked to its central
                    // hexagon. tri-mirror-radius decomposes all tiles first and
                    // then adds extra decompositions in radial rings.
                    if cfg.subdivision_strategy == SubdivisionStrategy::TriMirror
                        && !sym.contains((first.cx, first.cy))
                    {
                        for &i in &members {
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    let factor = subdivision_factor(
                        cfg.subdivision_strategy,
                        first.cx,
                        first.cy,
                        grid.0 as f64,
                        w as f64,
                        h as f64,
                    );
                    let p = if cfg.subdivision_strategy == SubdivisionStrategy::TriMirrorRadius {
                        // "All tiles will be decomposed subdivision_passes times".
                        1.0
                    } else {
                        (cfg.probability * factor).clamp(0.0, 1.0)
                    };
                    if rng.next_f64() >= p {
                        for &i in &members {
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    let options = decompositions(first.shape);
                    let fitting: Vec<&crate::hex::geometry::HexDecomposition> = options
                        .iter()
                        .filter(|d| decomposition_fits(&first, d))
                        .collect();
                    if fitting.is_empty() {
                        for &i in &members {
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    for &i in &members {
                        decos.remove_cell(&cells[i]);
                    }
                    let mut allowed: Vec<&crate::hex::geometry::HexDecomposition> = Vec::new();
                    for d in fitting {
                        let mut trials = Vec::new();
                        for &i in &members {
                            trials.extend(child_cells(&cells[i], d, 0));
                        }
                        if !decos.conflicts_with_cells(&trials) {
                            allowed.push(d);
                        }
                    }
                    if allowed.is_empty() {
                        for &i in &members {
                            decos.add_cell(&cells[i]);
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    let chosen = allowed[(rng.next_u64() as usize) % allowed.len()];
                    let mut all_children = Vec::new();
                    for &i in &members {
                        let group = next_group;
                        next_group += 1;
                        let mut children = child_cells(&cells[i], chosen, group);
                        for child in &mut children {
                            child.changed = false;
                        }
                        all_children.extend(children);
                    }
                    assign_designs_symmetric(&mut all_children, &mut decks, &mut rng, &sym, grid);
                    for child in &all_children {
                        decos.add_cell(child);
                    }
                    next.extend(all_children);
                }
            } else {
                for cell in cells {
                    if cell.depth != round {
                        next.push(cell);
                        continue;
                    }
                    let factor = subdivision_factor(
                        cfg.subdivision_strategy,
                        cell.cx,
                        cell.cy,
                        grid.0 as f64,
                        w as f64,
                        h as f64,
                    );
                    let p = (cfg.probability * factor).clamp(0.0, 1.0);
                    if rng.next_f64() >= p {
                        next.push(cell);
                        continue;
                    }
                    let options = decompositions(cell.shape);
                    let fitting: Vec<&crate::hex::geometry::HexDecomposition> = options
                        .iter()
                        .filter(|d| decomposition_fits(&cell, d))
                        .collect();
                    if fitting.is_empty() {
                        next.push(cell);
                        continue;
                    }

                    // Temporarily remove this cell's round decorations, then only
                    // keep decompositions whose new decorations agree in diameter
                    // wherever they land on an existing circle.
                    decos.remove_cell(&cell);
                    let mut allowed: Vec<&crate::hex::geometry::HexDecomposition> = Vec::new();
                    for d in fitting {
                        let trial = child_cells(&cell, d, 0);
                        if !decos.conflicts_with_cells(&trial) {
                            allowed.push(d);
                        }
                    }
                    if allowed.is_empty() {
                        decos.add_cell(&cell);
                        next.push(cell);
                        continue;
                    }
                    let chosen = allowed[(rng.next_u64() as usize) % allowed.len()];
                    let group = next_group;
                    next_group += 1;
                    let mut children = child_cells(&cell, chosen, group);
                    for child in &mut children {
                        child.changed = false;
                        assign_design(child, &mut decks, &mut rng);
                    }
                    for child in &children {
                        decos.add_cell(child);
                    }
                    next.extend(children);
                }
            }
            cells = next;
        }

        // TriMirrorRadius: after the base passes, iterate the current tiles and
        // add one more decomposition level per ring of
        // `tri_mirror_radius * tile_size`: a tile whose corners are all
        // outside `k` rings is decomposed once for ring k. Growth stops when a
        // tile is no longer fully outside the next ring or cannot be decomposed
        // further.
        if cfg.subdivision_strategy == SubdivisionStrategy::TriMirrorRadius {
            let sym = symmetry.expect("TriMirrorRadius always has a symmetry");
            let step = clamp_tri_mirror_radius(cfg.tri_mirror_radius) * cfg.base as f64;
            for ring in 1..=256usize {
                let threshold = step * ring as f64;
                let orbits = cell_orbits_of(&cells, &sym, grid);
                let mut next: Vec<HexCell> = Vec::with_capacity(cells.len());
                let mut any = false;
                for members in orbits {
                    let mut all_outside = true;
                    for &i in &members {
                        let poly = shape_polygon(&cells[i]);
                        if poly
                            .iter()
                            .any(|&pt| torus_distance(pt, sym.center, grid) <= threshold + 1e-9)
                        {
                            all_outside = false;
                            break;
                        }
                    }
                    if !all_outside {
                        for &i in &members {
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    let first = cells[members[0]];
                    let options = decompositions(first.shape);
                    let fitting: Vec<&crate::hex::geometry::HexDecomposition> = options
                        .iter()
                        .filter(|d| decomposition_fits(&first, d))
                        .collect();
                    if fitting.is_empty() {
                        for &i in &members {
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    for &i in &members {
                        decos.remove_cell(&cells[i]);
                    }
                    let mut allowed: Vec<&crate::hex::geometry::HexDecomposition> = Vec::new();
                    for d in fitting {
                        let mut trials = Vec::new();
                        for &i in &members {
                            trials.extend(child_cells(&cells[i], d, 0));
                        }
                        if !decos.conflicts_with_cells(&trials) {
                            allowed.push(d);
                        }
                    }
                    if allowed.is_empty() {
                        for &i in &members {
                            decos.add_cell(&cells[i]);
                            next.push(cells[i]);
                        }
                        continue;
                    }
                    let chosen = allowed[(rng.next_u64() as usize) % allowed.len()];
                    let mut all_children = Vec::new();
                    for &i in &members {
                        let group = next_group;
                        next_group += 1;
                        let mut children = child_cells(&cells[i], chosen, group);
                        for child in &mut children {
                            child.changed = false;
                        }
                        all_children.extend(children);
                    }
                    assign_designs_symmetric(&mut all_children, &mut decks, &mut rng, &sym, grid);
                    for child in &all_children {
                        decos.add_cell(child);
                    }
                    next.extend(all_children);
                    any = true;
                }
                cells = next;
                if !any {
                    break;
                }
            }
        }

        cells.sort_by_key(|c| c.depth);
        let buf = if maintain_buffer {
            vec![cfg.bg; grid.0 * SS * grid.1 * SS]
        } else {
            Vec::new()
        };

        let mut app = Self {
            w,
            h,
            cfg,
            layout,
            cells,
            decks,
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
            next_group,
            symmetry,
        };
        if maintain_buffer {
            let mut buf = std::mem::take(&mut app.buf);
            app.draw_torus_rect(
                Rect {
                    x: 0,
                    y: 0,
                    w: grid.0,
                    h: grid.1,
                },
                &mut buf,
            );
            app.buf = buf;
        }
        if cfg.mappings.is_warped() {
            app.init_warp();
        }
        app
    }

    pub fn grid(&self) -> (usize, usize) {
        self.grid
    }

    pub fn view(&self) -> (usize, usize) {
        self.view
    }

    pub fn w(&self) -> usize {
        self.w
    }

    pub fn h(&self) -> usize {
        self.h
    }

    pub fn cells(&self) -> &[HexCell] {
        &self.cells
    }

    pub fn changed_tile_rects(&self) -> Vec<Rect> {
        self.cells
            .iter()
            .filter(|c| c.changed)
            .map(|c| c.pixel_rect(self.grid))
            .collect()
    }

    pub fn changed_tile_rects_in(&self, dirty: &[Rect]) -> Vec<Rect> {
        self.cells
            .iter()
            .filter(|c| c.changed)
            .map(|c| c.pixel_rect(self.grid))
            .filter(|r| {
                dirty.iter().any(|d| {
                    r.x < d.x + d.w && r.x + r.w > d.x && r.y < d.y + d.h && r.y + r.h > d.y
                })
            })
            .collect()
    }

    pub fn has_pending_tile_changes(&self) -> bool {
        !self.torus_dirty.is_empty()
    }

    pub fn take_torus_dirty(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.torus_dirty)
    }

    pub fn torus_rgba(&self) -> Vec<u8> {
        rgba_from_u32(&self.periodic_source())
    }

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

    pub fn torus_rect_needs_wrap(&self, rect: Rect) -> bool {
        let margin = (OVERFLOW_SCALE * self.layout.r).ceil() as isize + 1;
        let (gw, gh) = (self.grid.0 as isize, self.grid.1 as isize);
        let x0 = rect.x as isize;
        let y0 = rect.y as isize;
        let x1 = x0 + rect.w as isize;
        let y1 = y0 + rect.h as isize;
        x0 < margin || y0 < margin || x1 + margin > gw || y1 + margin > gh
    }

    pub fn torus_bgra(&self) -> Vec<u8> {
        let src = self.periodic_source();
        let (gw, gh) = self.grid;
        shm_from_u32(&src, gw * SS, gh * SS)
    }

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

    pub fn torus_buffer_bgra(&self) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                self.buf.as_ptr() as *const u8,
                self.buf.len() * std::mem::size_of::<u32>(),
            )
        }
    }

    pub fn torus_buffer_stride(&self) -> usize {
        self.grid.0 * SS * 4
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
            Some(warped) => copy_shm_region(warped, self.w, rect, canvas),
            None => downsample_rect_from(&self.buf, self.grid.0, self.view, self.w, rect, canvas),
        }
    }

    pub fn hex_tile_instances(&self) -> Vec<HexTileInstance> {
        let (gw, gh) = (self.grid.0 as f64, self.grid.1 as f64);
        let mut out = Vec::with_capacity(self.cells.len());
        for c in &self.cells {
            let (x0, y0, x1, y1) = c.bounds();
            for dx in [-gw, 0.0, gw] {
                for dy in [-gh, 0.0, gh] {
                    let bx0 = x0 + dx;
                    let by0 = y0 + dy;
                    let bx1 = x1 + dx;
                    let by1 = y1 + dy;
                    if bx1 <= 0.0 || bx0 >= gw || by1 <= 0.0 || by0 >= gh {
                        continue;
                    }
                    out.push(HexTileInstance {
                        cx: (c.cx + dx) as f32,
                        cy: (c.cy + dy) as f32,
                        rx: c.rx as f32,
                        ry: c.ry as f32,
                        shape: c.shape,
                        design: c.design,
                        shape_rotation: c.shape_rotation,
                        design_rotation: c.design_rotation,
                        mirror: c.mirror,
                        invert: c.invert,
                        depth: c.depth,
                    });
                }
            }
        }
        out
    }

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

    fn cell_dirty_rects(&self, cell: &HexCell) -> Vec<Rect> {
        let (gw, gh) = (self.grid.0 as f64, self.grid.1 as f64);
        let (x0, y0, x1, y1) = cell.bounds();
        let mut out = Vec::new();
        for dx in [-gw, 0.0, gw] {
            for dy in [-gh, 0.0, gh] {
                let bx0 = (x0 + dx).max(0.0);
                let by0 = (y0 + dy).max(0.0);
                let bx1 = (x1 + dx).min(gw);
                let by1 = (y1 + dy).min(gh);
                if bx1 <= bx0 || by1 <= by0 {
                    continue;
                }
                let rect = Rect {
                    x: bx0.floor() as usize,
                    y: by0.floor() as usize,
                    w: (bx1.ceil() as usize).saturating_sub(bx0.floor() as usize),
                    h: (by1.ceil() as usize).saturating_sub(by0.floor() as usize),
                };
                let clipped = Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w.min(self.grid.0.saturating_sub(rect.x)),
                    h: rect.h.min(self.grid.1.saturating_sub(rect.y)),
                };
                if clipped.w > 0 && clipped.h > 0 {
                    out.push(clipped);
                }
            }
        }
        out
    }

    fn repaint_cell(&mut self, cell: &HexCell) -> Vec<Rect> {
        let rects = self.cell_dirty_rects(cell);
        for r in &rects {
            self.torus_dirty.push(*r);
        }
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
            return Vec::new();
        }
        let mut screen = Vec::new();
        for r in rects {
            self.repaint_pattern(r);
            if let Some(sr) = self.pattern_to_screen(r) {
                screen.push(sr);
            }
        }
        screen
    }

    /// Rotate `n` random tiles' designs by 60° and return the dirty rects.
    pub fn rotate(&mut self, n: usize) -> Vec<Rect> {
        if self.symmetry.is_some() {
            return self.rotate_tri_mirror(n);
        }
        if n == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let mut rects = Vec::with_capacity(n);
        for _ in 0..n {
            let idx = (self.rng.next_u64() as usize) % self.cells.len();
            // Step through the shape's valid design rotations only: 60° for
            // hexagons, 180° for diamonds and 120° for triangles. The inverse
            // base is aligned to the shape's vertices, so an arbitrary 60°
            // step on a diamond or triangle would rotate its complement base
            // out of alignment and make inverted tiles look wrong.
            let step = match self.cells[idx].shape {
                HexShape::Hex => 2,
                HexShape::Diamond => 6,
                HexShape::Triangle => 4,
            };
            self.cells[idx].design_rotation = (self.cells[idx].design_rotation + step) % 12;
            self.cells[idx].changed = true;
            let cell = self.cells[idx];
            rects.extend(self.repaint_cell(&cell));
        }
        self.warped_dirty(rects)
    }

    /// Replace `count` random tiles with a random different design family of
    /// the same shape (and a random allowed design rotation).
    pub fn mutate(&mut self, count: usize) -> Vec<Rect> {
        if self.symmetry.is_some() {
            return self.mutate_tri_mirror(count);
        }
        if count == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let mut rects = Vec::with_capacity(count);
        for _ in 0..count {
            let idx = (self.rng.next_u64() as usize) % self.cells.len();
            let shape = self.cells[idx].shape;
            let invert = self.cells[idx].invert;
            let current = self.cells[idx].design;
            let next = self
                .decks
                .random_other(shape, invert, &mut self.rng, current);
            if next == current {
                continue;
            }
            self.cells[idx].design = next;
            self.cells[idx].design_rotation =
                random_design_rotation(shape, next, &mut self.rng);
            self.cells[idx].changed = true;
            let cell = self.cells[idx];
            rects.extend(self.repaint_cell(&cell));
        }
        self.warped_dirty(rects)
    }

    fn make_design_for(&mut self, cell: &mut HexCell) {
        let shape = cell.shape;
        cell.design = self.decks.next(shape, cell.invert, &mut self.rng);
        cell.design_rotation = random_design_rotation(shape, cell.design, &mut self.rng);
    }

    /// Subdivide or join `n` random cells.
    pub fn resorb(&mut self, n: usize) -> Vec<Rect> {
        if self.symmetry.is_some() {
            return self.resorb_tri_mirror(n);
        }
        if n == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let mut rects = Vec::new();
        let max_depth = self.cfg.passes.min(6);
        let mut decos = DecorationSet::new(self.grid);
        for cell in &self.cells {
            decos.add_cell(cell);
        }
        for _ in 0..n {
            if self.cells.is_empty() {
                break;
            }
            let idx = (self.rng.next_u64() as usize) % self.cells.len();
            let cell = self.cells[idx];
            let factor = subdivision_factor(
                self.cfg.subdivision_strategy,
                cell.cx,
                cell.cy,
                self.grid.0 as f64,
                self.w as f64,
                self.h as f64,
            );
            let p = (self.cfg.probability * factor).clamp(0.0, 1.0);
            let roll = self.rng.next_f64();

            if roll < p {
                // Subdivide, if under the depth limit and a decomposition fits
                // without putting circles of different diameters at one point.
                if cell.depth >= max_depth {
                    continue;
                }
                let options = decompositions(cell.shape);
                let fitting: Vec<&crate::hex::geometry::HexDecomposition> = options
                    .iter()
                    .filter(|d| decomposition_fits(&cell, d))
                    .collect();
                if fitting.is_empty() {
                    continue;
                }
                decos.remove_cell(&cell);
                let mut allowed: Vec<&crate::hex::geometry::HexDecomposition> = Vec::new();
                for d in fitting {
                    let trial = child_cells(&cell, d, 0);
                    if !decos.conflicts_with_cells(&trial) {
                        allowed.push(d);
                    }
                }
                if allowed.is_empty() {
                    decos.add_cell(&cell);
                    continue;
                }
                let chosen = allowed[(self.rng.next_u64() as usize) % allowed.len()];
                let group = self.next_group;
                self.next_group += 1;
                let mut children = child_cells(&cell, chosen, group);
                for child in &mut children {
                    child.changed = true;
                    self.make_design_for(child);
                }
                self.cells.swap_remove(idx);
                let parent_rects = self.cell_dirty_rects(&cell);
                for child in &children {
                    decos.add_cell(child);
                }
                self.cells.extend(children);
                self.cells.sort_by_key(|c| c.depth);
                for r in parent_rects {
                    self.torus_dirty.push(r);
                }
                self.torus_dirty.push(Rect {
                    x: 0,
                    y: 0,
                    w: self.grid.0,
                    h: self.grid.1,
                });
                if self.maintain_buffer {
                    for r in self.cell_dirty_rects(&cell) {
                        self.repaint_pattern(r);
                        if let Some(sr) = self.pattern_to_screen(r) {
                            rects.push(sr);
                        }
                    }
                }
            } else {
                // Join children back into their parent.
                if cell.depth == 0 || cell.group == 0 || cell.parent.is_none() {
                    continue;
                }
                let group = cell.group;
                let parent = cell.parent.unwrap();
                let members: Vec<usize> = self
                    .cells
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.group == group && c.depth == cell.depth)
                    .map(|(i, _)| i)
                    .collect();
                if members.len() != cell.group_size as usize {
                    continue;
                }
                let member_cells: Vec<HexCell> =
                    members.iter().map(|&i| self.cells[i]).collect();
                let mut new_parent = HexCell {
                    cx: parent.cx,
                    cy: parent.cy,
                    rx: parent.rx,
                    ry: parent.ry,
                    shape: parent.shape,
                    design: 0,
                    shape_rotation: parent.shape_rotation,
                    design_rotation: 0,
                    mirror: parent.mirror,
                    invert: parent.invert,
                    depth: parent.depth,
                    changed: true,
                    group: 0,
                    parent: None,
                    group_size: 0,
                };
                self.make_design_for(&mut new_parent);
                for mc in &member_cells {
                    decos.remove_cell(mc);
                }
                if decos.conflicts_with_cell(&new_parent) {
                    for mc in &member_cells {
                        decos.add_cell(mc);
                    }
                    continue;
                }
                decos.add_cell(&new_parent);
                let old_rects: Vec<Rect> = member_cells
                    .iter()
                    .flat_map(|mc| self.cell_dirty_rects(mc))
                    .collect();
                let mut sorted = members.clone();
                sorted.sort_unstable();
                for &i in sorted.iter().rev() {
                    self.cells.remove(i);
                }
                self.cells.push(new_parent);
                self.cells.sort_by_key(|c| c.depth);
                for r in old_rects {
                    self.torus_dirty.push(r);
                }
                self.torus_dirty.push(Rect {
                    x: 0,
                    y: 0,
                    w: self.grid.0,
                    h: self.grid.1,
                });
                if self.maintain_buffer {
                    // Joining can remove overhanging ink outside the new
                    // parent's bounds, so redraw the whole torus and report
                    // the full screen as dirty (joins are rare).
                    self.repaint_pattern(Rect {
                        x: 0,
                        y: 0,
                        w: self.grid.0,
                        h: self.grid.1,
                    });
                    rects.push(Rect {
                        x: 0,
                        y: 0,
                        w: self.w,
                        h: self.h,
                    });
                }
            }
        }
        self.warped_dirty(rects)
    }

    fn rotate_tri_mirror(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let sym = self.symmetry.unwrap();
        let orbits = cell_orbits_of(&self.cells, &sym, self.grid);
        let mut rects = Vec::with_capacity(n);
        for _ in 0..n {
            let oi = (self.rng.next_u64() as usize) % orbits.len();
            let members = &orbits[oi];
            let first = self.cells[members[0]];
            let (_, g0) = sym.fold_periodic((first.cx, first.cy), self.grid);
            let source_ink = inverse_angle(first.ink_rotation(), g0);
            let step = rotation_step(first.shape);
            let new_source_ink = (source_ink + step) % 12;
            for &i in members {
                let (_, g) = sym.fold_periodic((self.cells[i].cx, self.cells[i].cy), self.grid);
                let target_ink = forward_angle(new_source_ink, g);
                self.cells[i].design_rotation =
                    (target_ink + 12 - self.cells[i].shape_rotation % 12) % 12;
                self.cells[i].mirror = mirror_bit(g);
                self.cells[i].changed = true;
            }
            for &i in members {
                let cell = self.cells[i];
                rects.extend(self.repaint_cell(&cell));
            }
        }
        self.warped_dirty(rects)
    }

    fn mutate_tri_mirror(&mut self, count: usize) -> Vec<Rect> {
        if count == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let sym = self.symmetry.unwrap();
        let orbits = cell_orbits_of(&self.cells, &sym, self.grid);
        let mut rects = Vec::with_capacity(count);
        for _ in 0..count {
            let oi = (self.rng.next_u64() as usize) % orbits.len();
            let members = &orbits[oi];
            let first = self.cells[members[0]];
            let shape = first.shape;
            let current = first.design;
            let next = self
                .decks
                .random_other(shape, first.invert, &mut self.rng, current);
            if next == current {
                continue;
            }
            let (_, g0) = sym.fold_periodic((first.cx, first.cy), self.grid);
            let source_shape = inverse_angle(first.shape_rotation, g0);
            let dr = random_design_rotation(shape, next, &mut self.rng);
            let source_ink = (source_shape + dr) % 12;
            for &i in members {
                let (_, g) = sym.fold_periodic((self.cells[i].cx, self.cells[i].cy), self.grid);
                let target_ink = forward_angle(source_ink, g);
                self.cells[i].design = next;
                self.cells[i].design_rotation =
                    (target_ink + 12 - self.cells[i].shape_rotation % 12) % 12;
                self.cells[i].mirror = mirror_bit(g);
                self.cells[i].changed = true;
            }
            for &i in members {
                let cell = self.cells[i];
                rects.extend(self.repaint_cell(&cell));
            }
        }
        self.warped_dirty(rects)
    }

    fn resorb_tri_mirror(&mut self, n: usize) -> Vec<Rect> {
        if n == 0 || self.cells.is_empty() {
            return Vec::new();
        }
        let sym = self.symmetry.unwrap();
        let mut rects = Vec::new();
        let max_depth = self.cfg.passes.min(6);
        let full_torus = Rect {
            x: 0,
            y: 0,
            w: self.grid.0,
            h: self.grid.1,
        };
        let full_screen = Rect {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        };
        let mut decos = DecorationSet::new(self.grid);
        for cell in &self.cells {
            decos.add_cell(cell);
        }
        for _ in 0..n {
            if self.cells.is_empty() {
                break;
            }
            let orbits = cell_orbits_of(&self.cells, &sym, self.grid);
            let oi = (self.rng.next_u64() as usize) % orbits.len();
            let members = orbits[oi].clone();
            let first = self.cells[members[0]];
            let p = if sym.contains((first.cx, first.cy)) {
                self.cfg.probability.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let roll = self.rng.next_f64();
            if roll < p {
                // Subdivide every parent in the orbit with the same rule.
                if first.depth >= max_depth {
                    continue;
                }
                let options = decompositions(first.shape);
                let fitting: Vec<&crate::hex::geometry::HexDecomposition> = options
                    .iter()
                    .filter(|d| decomposition_fits(&first, d))
                    .collect();
                if fitting.is_empty() {
                    continue;
                }
                for &i in &members {
                    decos.remove_cell(&self.cells[i]);
                }
                let mut allowed: Vec<&crate::hex::geometry::HexDecomposition> = Vec::new();
                for d in fitting {
                    let mut trials = Vec::new();
                    for &i in &members {
                        trials.extend(child_cells(&self.cells[i], d, 0));
                    }
                    if !decos.conflicts_with_cells(&trials) {
                        allowed.push(d);
                    }
                }
                if allowed.is_empty() {
                    for &i in &members {
                        decos.add_cell(&self.cells[i]);
                    }
                    continue;
                }
                let chosen = allowed[(self.rng.next_u64() as usize) % allowed.len()];
                let mut all_children = Vec::new();
                for &i in &members {
                    let group = self.next_group;
                    self.next_group += 1;
                    let mut children = child_cells(&self.cells[i], chosen, group);
                    for child in &mut children {
                        child.changed = true;
                    }
                    all_children.extend(children);
                }
                assign_designs_symmetric(
                    &mut all_children,
                    &mut self.decks,
                    &mut self.rng,
                    &sym,
                    self.grid,
                );
                for child in &all_children {
                    decos.add_cell(child);
                }
                let mut sorted = members.clone();
                sorted.sort_unstable();
                for &i in sorted.iter().rev() {
                    self.cells.remove(i);
                }
                self.cells.extend(all_children);
                self.cells.sort_by_key(|c| c.depth);
                self.torus_dirty.push(full_torus);
                if self.maintain_buffer {
                    self.repaint_pattern(full_torus);
                    rects.push(full_screen);
                }
            } else {
                // Join every sibling group touched by this orbit.
                if first.depth == 0 {
                    continue;
                }
                let mut groups: Vec<u64> = Vec::new();
                let mut all_group_indices: Vec<usize> = Vec::new();
                let mut new_parents: Vec<HexCell> = Vec::new();
                let mut ok = true;
                for &i in &members {
                    let g = self.cells[i].group;
                    if g == 0 || groups.contains(&g) {
                        if g == 0 {
                            ok = false;
                            break;
                        }
                        continue;
                    }
                    groups.push(g);
                    let depth = self.cells[i].depth;
                    let idxs: Vec<usize> = self
                        .cells
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.group == g && c.depth == depth)
                        .map(|(j, _)| j)
                        .collect();
                    if idxs.len() != self.cells[idxs[0]].group_size as usize {
                        ok = false;
                        break;
                    }
                    let parent = match self.cells[idxs[0]].parent {
                        Some(p) => p,
                        None => {
                            ok = false;
                            break;
                        }
                    };
                    let np = HexCell {
                        cx: parent.cx,
                        cy: parent.cy,
                        rx: parent.rx,
                        ry: parent.ry,
                        shape: parent.shape,
                        design: 0,
                        shape_rotation: parent.shape_rotation,
                        design_rotation: 0,
                        mirror: parent.mirror,
                        invert: parent.invert,
                        depth: parent.depth,
                        changed: true,
                        group: 0,
                        parent: None,
                        group_size: 0,
                    };
                    new_parents.push(np);
                    all_group_indices.extend(idxs);
                }
                if !ok || groups.is_empty() {
                    continue;
                }
                all_group_indices.sort_unstable();
                all_group_indices.dedup();
                for &i in &all_group_indices {
                    decos.remove_cell(&self.cells[i]);
                }
                if decos.conflicts_with_cells(&new_parents) {
                    for &i in &all_group_indices {
                        decos.add_cell(&self.cells[i]);
                    }
                    continue;
                }
                assign_designs_symmetric(
                    &mut new_parents,
                    &mut self.decks,
                    &mut self.rng,
                    &sym,
                    self.grid,
                );
                for parent in &new_parents {
                    decos.add_cell(parent);
                }
                for &i in all_group_indices.iter().rev() {
                    self.cells.remove(i);
                }
                self.cells.extend(new_parents);
                self.cells.sort_by_key(|c| c.depth);
                self.torus_dirty.push(full_torus);
                if self.maintain_buffer {
                    self.repaint_pattern(full_torus);
                    rects.push(full_screen);
                }
            }
        }
        self.warped_dirty(rects)
    }

    pub fn periodic_source(&self) -> Vec<u32> {
        let (gw, gh) = self.grid;
        let (cw, ch) = (gw * SS, gh * SS);
        let mut buf = vec![self.cfg.bg; cw * ch];
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8);
        let band_rows = gh.div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (i, chunk) in buf.chunks_mut(band_rows * SS * cw).enumerate() {
                let y0 = i * band_rows;
                let rows = chunk.len() / (cw * SS);
                let rect = Rect {
                    x: 0,
                    y: y0,
                    w: gw,
                    h: rows,
                };
                scope.spawn(move || self.draw_torus_rect(rect, chunk));
            }
        });
        buf
    }

    fn draw_torus_rect(&self, rect: Rect, out: &mut [u32]) {
        let cfg = &self.cfg;
        let clip = Clip {
            x0: 0,
            y0: 0,
            x1: rect.w * SS,
            y1: rect.h * SS,
        };
        let (gw, gh) = (self.grid.0 as f64, self.grid.1 as f64);
        for cell in &self.cells {
            let (x0, y0, x1, y1) = cell.bounds();
            for dx in [-gw, 0.0, gw] {
                for dy in [-gh, 0.0, gh] {
                    if x1 + dx <= rect.x as f64
                        || x0 + dx >= (rect.x + rect.w) as f64
                        || y1 + dy <= rect.y as f64
                        || y0 + dy >= (rect.y + rect.h) as f64
                    {
                        continue;
                    }
                    draw_design(
                        out,
                        rect.w,
                        rect.h,
                        cell,
                        dx - rect.x as f64,
                        dy - rect.y as f64,
                        cfg.fg,
                        clip,
                    );
                }
            }
        }
        if cfg.outline_hex_tiles {
            for cell in &self.cells {
                // Inset the outline by one output pixel so it sits just inside
                // the notional cell boundary; inverted cells are blue.
                let poly = shape_points_inset(
                    cell.shape,
                    cell.shape_rotation,
                    cell.cx,
                    cell.cy,
                    cell.rx,
                    cell.ry,
                    1.0,
                );
                let color = if cell.invert { 0xFF0000FF } else { 0xFFFF0000 };
                let (x0, y0, x1, y1) = cell.bounds();
                for dx in [-gw, 0.0, gw] {
                    for dy in [-gh, 0.0, gh] {
                        if x1 + dx <= rect.x as f64
                            || x0 + dx >= (rect.x + rect.w) as f64
                            || y1 + dy <= rect.y as f64
                            || y0 + dy >= (rect.y + rect.h) as f64
                        {
                            continue;
                        }
                        draw_polygon_border(
                            out,
                            rect.w,
                            rect.h,
                            &poly,
                            dx - rect.x as f64,
                            dy - rect.y as f64,
                            color,
                            clip,
                        );
                    }
                }
            }
        }
        if cfg.debug_tiles {
            for cell in &self.cells {
                if !cell.changed {
                    continue;
                }
                let (x0, y0, x1, y1) = cell.bounds();
                for dx in [-gw, 0.0, gw] {
                    for dy in [-gh, 0.0, gh] {
                        draw_rect_border(
                            out,
                            rect.w,
                            rect.h,
                            x0 + dx - rect.x as f64,
                            y0 + dy - rect.y as f64,
                            x1 + dx - rect.x as f64,
                            y1 + dy - rect.y as f64,
                            0xFFFF0000,
                            clip,
                        );
                    }
                }
            }
        }
    }

    fn repaint_pattern(&mut self, rect: Rect) {
        let gw = self.grid.0;
        let gh = self.grid.1;
        let cw = gw * SS;
        let ch = gh * SS;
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
        let (gwf, ghf) = (gw as f64, gh as f64);
        let fg = self.cfg.fg;
        for cell in &self.cells {
            let (bx0, by0, bx1, by1) = cell.bounds();
            for dx in [-gwf, 0.0, gwf] {
                for dy in [-ghf, 0.0, ghf] {
                    if bx1 + dx <= rect.x as f64
                        || bx0 + dx >= (rect.x + rect.w) as f64
                        || by1 + dy <= rect.y as f64
                        || by0 + dy >= (rect.y + rect.h) as f64
                    {
                        continue;
                    }
                    draw_design(&mut self.buf, gw, gh, cell, dx, dy, fg, clip);
                }
            }
        }
        if self.cfg.outline_hex_tiles {
            for cell in &self.cells {
                let poly = shape_points_inset(
                    cell.shape,
                    cell.shape_rotation,
                    cell.cx,
                    cell.cy,
                    cell.rx,
                    cell.ry,
                    1.0,
                );
                let color = if cell.invert { 0xFF0000FF } else { 0xFFFF0000 };
                let (x0, y0, x1, y1) = cell.bounds();
                for dx in [-gwf, 0.0, gwf] {
                    for dy in [-ghf, 0.0, ghf] {
                        if x1 + dx <= rect.x as f64
                            || x0 + dx >= (rect.x + rect.w) as f64
                            || y1 + dy <= rect.y as f64
                            || y0 + dy >= (rect.y + rect.h) as f64
                        {
                            continue;
                        }
                        draw_polygon_border(
                            &mut self.buf,
                            gw,
                            gh,
                            &poly,
                            dx,
                            dy,
                            color,
                            clip,
                        );
                    }
                }
            }
        }
        if self.cfg.debug_tiles {
            for cell in &self.cells {
                if !cell.changed {
                    continue;
                }
                let (bx0, by0, bx1, by1) = cell.bounds();
                for dx in [-gwf, 0.0, gwf] {
                    for dy in [-ghf, 0.0, ghf] {
                        draw_rect_border(
                            &mut self.buf,
                            gw,
                            gh,
                            bx0 + dx,
                            by0 + dy,
                            bx1 + dx,
                            by1 + dy,
                            0xFFFF0000,
                            clip,
                        );
                    }
                }
            }
        }
    }

    fn warped_dirty(&mut self, rects: Vec<Rect>) -> Vec<Rect> {
        if self.warped.is_none() {
            return rects;
        }
        self.refresh_warp_if_due().into_iter().collect()
    }

    fn init_warp(&mut self) {
        self.warp = Some(WarpLut::new(self.w, self.h, self.grid, self.cfg));
        self.warped = Some(vec![self.cfg.bg; self.w * self.h]);
        self.last_warp = Some(Instant::now());
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
    }

    pub fn set_animation_time(&mut self, animation_time: f64) {
        if self.animation_time == animation_time {
            return;
        }
        self.animation_time = animation_time;
        if self.warp.is_some() && self.cfg.mappings.is_warped() {
            self.warp = Some(WarpLut::new_with_animation(
                self.w, self.h, self.grid, self.cfg, animation_time,
            ));
            let _ = self.refresh_warp_now();
        }
    }

    pub fn refresh_warp_now(&mut self) -> Option<Rect> {
        self.warp.as_ref()?;
        self.warped.as_ref()?;
        self.last_warp = Some(Instant::now());
        let periodic = self.periodic_source();
        let mips = WarpMips::from_ss(&periodic, self.grid.0, self.grid.1);
        let lut = self.warp.as_ref().unwrap();
        let warped = self.warped.as_mut().unwrap();
        warp_image(&mips, lut, warped, self.w, self.h);
        Some(Rect {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        })
    }

    fn refresh_warp_if_due(&mut self) -> Option<Rect> {
        if let Some(last) = self.last_warp {
            if last.elapsed() < WARP_MIN_INTERVAL {
                return None;
            }
        }
        self.refresh_warp_now()
    }
}

/// Shortest toroidal distance between two pattern-space points.
fn torus_distance(p: (f64, f64), center: (f64, f64), grid: (usize, usize)) -> f64 {
    let gw = grid.0 as f64;
    let gh = grid.1 as f64;
    let mut dx = (p.0 - center.0).rem_euclid(gw);
    if gw - dx < dx {
        dx = gw - dx;
    }
    let mut dy = (p.1 - center.1).rem_euclid(gh);
    if gh - dy < dy {
        dy = gh - dy;
    }
    (dx * dx + dy * dy).sqrt()
}

/// Rotation step (in 30° units) through a shape's valid design rotations.
fn rotation_step(shape: HexShape) -> u8 {
    match shape {
        HexShape::Hex => 2,
        HexShape::Diamond => 6,
        HexShape::Triangle => 4,
    }
}

/// Group cells into TriMirror orbits (same folded position, shape and depth).
fn cell_orbits_of(
    cells: &[HexCell],
    sym: &TriMirrorSymmetry,
    period: (usize, usize),
) -> Vec<Vec<usize>> {
    let mut map: HashMap<(i64, i64, u8, usize), usize> = HashMap::new();
    let mut orbits: Vec<Vec<usize>> = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let key = orbit_key(cell, sym, period);
        let idx = map.entry(key).or_insert_with(|| {
            orbits.push(Vec::new());
            orbits.len() - 1
        });
        orbits[*idx].push(i);
    }
    orbits
}

fn orbit_key(
    cell: &HexCell,
    sym: &TriMirrorSymmetry,
    period: (usize, usize),
) -> (i64, i64, u8, usize) {
    let (q, _) = sym.fold_periodic((cell.cx, cell.cy), period);
    (
        (q.0 * 100.0).round() as i64,
        (q.1 * 100.0).round() as i64,
        cell.shape.as_u8(),
        cell.depth,
    )
}

/// Assign motif families and rotations to `cells` so that cells in the same
/// TriMirror orbit get the same motif, with reflections applied where needed.
fn assign_designs_symmetric(
    cells: &mut [HexCell],
    decks: &mut DesignDecks,
    rng: &mut Rng,
    sym: &TriMirrorSymmetry,
    period: (usize, usize),
) {
    let mut orbit_map: HashMap<(i64, i64, u8, usize), usize> = HashMap::new();
    let mut orbits: Vec<Vec<usize>> = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let key = orbit_key(cell, sym, period);
        let idx = *orbit_map.entry(key).or_insert_with(|| {
            orbits.push(Vec::new());
            orbits.len() - 1
        });
        orbits[idx].push(i);
    }
    for indices in orbits {
        let shape = cells[indices[0]].shape;
        let invert = cells[indices[0]].invert;
        let design = decks.next(shape, invert, rng);
        let dr = random_design_rotation(shape, design, rng);
        // Recover the source shape orientation under the first member's
        // inverse symmetry, so the canonical design angle is well-defined even
        // when shape_rotation values differ by a shape symmetry.
        let (_, g0) = sym.fold_periodic((cells[indices[0]].cx, cells[indices[0]].cy), period);
        let source_shape = inverse_angle(cells[indices[0]].shape_rotation, g0);
        let source_ink = (source_shape + dr) % 12;
        for &i in &indices {
            let (_, elem) = sym.fold_periodic((cells[i].cx, cells[i].cy), period);
            let target_ink = forward_angle(source_ink, elem);
            cells[i].design = design;
            cells[i].design_rotation = (target_ink + 12 - cells[i].shape_rotation % 12) % 12;
            cells[i].mirror = mirror_bit(elem);
        }
    }
}

fn assign_design(cell: &mut HexCell, decks: &mut DesignDecks, rng: &mut Rng) {
    let shape = cell.shape;
    cell.design = decks.next(shape, cell.invert, rng);
    cell.design_rotation = random_design_rotation(shape, cell.design, rng);
}
