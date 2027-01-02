use crate::config::{Config, Tiling};
use crate::hex::geometry::{
    child_cells, decomposition_fits, decompositions, design_point, shape_polygon, shape_vertices,
    HexCell, HexShape, OVERFLOW_SCALE,
};
use crate::hex::layout::HexLayout;
use crate::hex::motifs;
use crate::media::hex_motif_atlas;
use crate::raster::Rect;
use crate::rng::stable_seed;
use crate::Pattern;

fn area(poly: &[(f64, f64)]) -> f64 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (x1, y1) = poly[i];
        let (x2, y2) = poly[(i + 1) % poly.len()];
        a += x1 * y2 - x2 * y1;
    }
    a.abs() / 2.0
}

fn inside(pt: (f64, f64), poly: &[(f64, f64)]) -> bool {
    let (x, y) = pt;
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (x1, y1) = poly[i];
        let (x2, y2) = poly[(i + 1) % n];
        if ((y1 > y) != (y2 > y)) && (x < (x2 - x1) * (y - y1) / (y2 - y1) + x1) {
            c = !c;
        }
    }
    c
}

fn synthetic_cell(shape: HexShape) -> HexCell {
    HexCell {
        cx: 0.0,
        cy: 0.0,
        rx: 1.0,
        ry: 1.0,
        shape,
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

#[test]
fn decomposition_rules_partition_parents_exactly() {
    for shape in [HexShape::Hex, HexShape::Diamond, HexShape::Triangle] {
        let parent = shape_vertices(shape);
        let parent_area = area(parent);
        let rules = decompositions(shape);
        assert_eq!(rules.len(), 2, "{shape:?} should have two decompositions");
        for rule in rules {
            let parent_cell = synthetic_cell(shape);
            let mut large = parent_cell;
            large.rx = 100.0;
            large.ry = 100.0;
            assert!(
                decomposition_fits(&large, rule),
                "{} should fit a large cell",
                rule.name
            );
            let children = child_cells(&parent_cell, rule, 1);
            assert_eq!(children.len(), rule.children.len());
            let child_polys: Vec<Vec<(f64, f64)>> =
                children.iter().map(shape_polygon).collect();
            let child_area: f64 = child_polys.iter().map(|p| area(p)).sum();
            assert!(
                (child_area - parent_area).abs() < 1e-9,
                "{}: child area {child_area} != parent {parent_area}",
                rule.name
            );

            // Deterministic sample points inside the parent are covered exactly once.
            let mut state: u64 = 0x1234_5678_9ABC_DEF0;
            let mut covered = 0usize;
            for _ in 0..4000 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let fx = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.4 - 1.2;
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let fy = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.4 - 1.2;
                if !inside((fx, fy), parent) {
                    continue;
                }
                covered += 1;
                let hits = child_polys
                    .iter()
                    .filter(|p| inside((fx, fy), p))
                    .count();
                assert_eq!(hits, 1, "{}: point ({fx},{fy}) covered {hits} times", rule.name);
            }
            assert!(covered > 500, "{}: too few samples inside parent", rule.name);
        }
    }
}

#[test]
fn decomposition_shapes_and_counts() {
    let shapes = |s: HexShape| -> Vec<Vec<HexShape>> {
        decompositions(s)
            .iter()
            .map(|d| d.children.iter().map(|c| c.shape).collect())
            .collect()
    };
    assert_eq!(
        shapes(HexShape::Hex),
        vec![
            vec![HexShape::Diamond; 3],
            vec![HexShape::Triangle; 6],
        ]
    );
    assert_eq!(
        shapes(HexShape::Diamond),
        vec![
            vec![HexShape::Triangle; 2],
            vec![HexShape::Hex, HexShape::Triangle, HexShape::Triangle],
        ]
    );
    assert_eq!(
        shapes(HexShape::Triangle),
        vec![
            vec![HexShape::Triangle; 4],
            vec![HexShape::Hex, HexShape::Triangle, HexShape::Triangle, HexShape::Triangle],
        ]
    );
}

#[test]
fn motif_catalog_matches_the_reference_manifest() {
    let families = motifs::families();
    assert_eq!(families.len(), 10);
    assert_eq!(motifs::atlas_cell_count(), 20);
    assert_eq!(
        motifs::names(),
        vec![
            "hex-longdiv",
            "hex-shortdiv",
            "hex-sixdotsdonut",
            "hex-foureyes",
            "hex-sextopus",
            "hex-sextopusback",
            "diamond-shortarcs",
            "diamond-joinall",
            "tri-joinall",
            "tri-threedots",
        ]
    );
    assert_eq!(motifs::family_count(HexShape::Hex), 6);
    assert_eq!(motifs::family_count(HexShape::Diamond), 2);
    assert_eq!(motifs::family_count(HexShape::Triangle), 2);
    assert_eq!(motifs::design_rotations(HexShape::Hex, 0), &[0, 2, 4, 6, 8, 10]);
    assert_eq!(motifs::design_rotations(HexShape::Diamond, 0), &[0, 6]);
    assert_eq!(motifs::design_rotations(HexShape::Triangle, 0), &[0, 4, 8]);

    // Count canonical r-0 ink + inverse outlines and vertices.
    let mut polygons = 0usize;
    let mut vertices = 0usize;
    let mut hole_vertices = 0usize;
    let mut holes = 0usize;
    for fam in families {
        for polys in [fam.ink, fam.inverse] {
            for p in polys {
                polygons += 1;
                vertices += p.exterior.len();
                for h in p.holes {
                    holes += 1;
                    hole_vertices += h.len();
                }
            }
        }
    }
    assert_eq!(polygons, 62);
    assert_eq!(vertices, 6867);
    assert_eq!(holes, 3);
    assert_eq!(hole_vertices, 90);

    let longdiv = motifs::family(HexShape::Hex, 0);
    assert_eq!(longdiv.ink.len(), 3);
    assert_eq!(longdiv.ink.iter().map(|p| p.exterior.len()).sum::<usize>(), 474);
    let foureyes = motifs::family(HexShape::Hex, 3);
    assert_eq!(foureyes.inverse.len(), 2);
    assert_eq!(foureyes.inverse.iter().map(|p| p.exterior.len()).sum::<usize>(), 402);
    let threedots = motifs::family(HexShape::Triangle, 1);
    assert_eq!(threedots.ink.len(), 3);
    assert_eq!(threedots.ink.iter().map(|p| p.exterior.len()).sum::<usize>(), 72);
}

#[test]
fn hex_atlas_has_20_cells_at_expected_size() {
    let atlas = hex_motif_atlas(180);
    assert_eq!(atlas.cols, 5);
    assert_eq!(atlas.rows, 4);
    assert_eq!(atlas.width, 2880);
    assert_eq!(atlas.height, 2304);
    assert_eq!(atlas.radius, 180);
    assert_eq!(atlas.margin, 108);
    assert_eq!(atlas.r8.len(), 2880 * 2304);
    let ink = atlas.r8.iter().filter(|&&v| v != 0).count();
    assert!(ink > 0, "hex atlas has no ink");

    // Every canonical cell receives some ink.
    let cell_w = 576usize;
    for cell in 0..20usize {
        let col = cell % 5;
        let row = cell / 5;
        let mut has_ink = false;
        for y in row * cell_w..(row + 1) * cell_w {
            let start = y * atlas.width + col * cell_w;
            if atlas.r8[start..start + cell_w].iter().any(|&v| v != 0) {
                has_ink = true;
                break;
            }
        }
        assert!(has_ink, "atlas cell {cell} is empty");
    }
}

#[test]
fn hex_layout_period_and_centres() {
    let layout = HexLayout::new(1920, 1080, 180);
    assert_eq!(layout.r, 90.0);
    assert_eq!(layout.nx, 8);
    assert_eq!(layout.ny, 7);
    assert_eq!(layout.grid, (2160, 1091));
    assert_eq!(layout.sx, 90.0);
    assert!((layout.sy - 1091.0 / (7.0 * 3.0_f64.sqrt())).abs() < 1e-9);
    assert_eq!(layout.top_level_count(), 112);
    let cells = layout.top_level_cells();
    assert_eq!(cells.len(), 112);
    assert_eq!(cells[0].shape, HexShape::Hex);
    assert!((cells[0].cx).abs() < 1e-12 && (cells[0].cy).abs() < 1e-12);
    assert!((cells[1].cx - 135.0).abs() < 1e-9);
    assert!((cells[1].cy - 0.8660254037844386 * layout.sy).abs() < 1e-9);

    // Every point on the torus is covered by exactly one top-level hexagon
    // (including wrapped copies).
    let (gw, gh) = (layout.grid.0 as f64, layout.grid.1 as f64);
    let polys: Vec<Vec<(f64, f64)>> = cells.iter().map(shape_polygon).collect();
    let mut state: u64 = 0xDEAD_BEEF_CAFE_F00D;
    for _ in 0..2000 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let px = ((state >> 11) as f64) / ((1u64 << 53) as f64) * gw;
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let py = ((state >> 11) as f64) / ((1u64 << 53) as f64) * gh;
        let mut hits = 0;
        for poly in &polys {
            for dx in [-gw, 0.0, gw] {
                for dy in [-gh, 0.0, gh] {
                    if inside_shifted((px, py), poly, dx, dy) {
                        hits += 1;
                    }
                }
            }
        }
        assert_eq!(hits, 1, "point ({px},{py}) covered {hits} times");
    }
}

fn inside_shifted(pt: (f64, f64), poly: &[(f64, f64)], dx: f64, dy: f64) -> bool {
    let shifted: Vec<(f64, f64)> = poly.iter().map(|&(x, y)| (x + dx, y + dy)).collect();
    inside(pt, &shifted)
}

fn hex_cfg(base: usize, passes: usize, probability: f64) -> Config {
    Config {
        base,
        passes,
        probability,
        subdivision_strategy: crate::SubdivisionStrategy::None,
        fg: 0xFFFF_FFFF,
        bg: 0xFF00_0000,
        debug_tiles: false,
        excluded: 0,
        tiling: Tiling::HexagonalCarlsonSmith,
        ..Config::default()
    }
}

#[test]
fn hex_pattern_generation_and_decomposition() {
    // passes = 0, probability = 1: only the top-level hexes.
    let cfg = hex_cfg(64, 0, 1.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    assert_eq!(p.tiling(), Tiling::HexagonalCarlsonSmith);
    assert_eq!(p.grid(), (384, 277));
    let h = p.hex();
    assert_eq!(h.cells().len(), 40); // 2 * nx(4) * ny(5)
    assert!(h.cells().iter().all(|c| c.shape == HexShape::Hex && c.depth == 0));
    assert!(p.tile_instances().is_empty());
    assert!(!p.hex_tile_instances().is_empty());

    // passes = 1, probability = 1: every top-level hex is decomposed into
    // either 3 diamonds or 6 triangles; group sizes match the rule.
    let cfg = hex_cfg(64, 1, 1.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let cells = p.hex().cells();
    assert!(cells.iter().all(|c| c.depth == 1));
    assert!(cells.iter().all(|c| c.shape != HexShape::Hex));
    let mut groups = std::collections::BTreeMap::<u64, Vec<HexShape>>::new();
    for c in cells {
        groups.entry(c.group).or_default().push(c.shape);
    }
    assert_eq!(groups.len(), 40);
    for shapes in groups.values() {
        if shapes.len() == 3 {
            assert!(shapes.iter().all(|&s| s == HexShape::Diamond));
        } else {
            assert_eq!(shapes.len(), 6);
            assert!(shapes.iter().all(|&s| s == HexShape::Triangle));
        }
    }
    // Both decomposition choices appear across 40 hexes with high certainty;
    // with our deterministic seed check they are not all identical.
    assert!(groups.values().any(|v| v.len() == 3));
    assert!(groups.values().any(|v| v.len() == 6));

    // passes = 3, probability = 1 contains all three shapes (hexes
    // reappear as children of diamonds and triangles).
    let cfg = hex_cfg(64, 3, 1.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let shapes: std::collections::HashSet<HexShape> =
        p.hex().cells().iter().map(|c| c.shape).collect();
    assert!(shapes.contains(&HexShape::Hex));
    assert!(shapes.contains(&HexShape::Diamond));
    assert!(shapes.contains(&HexShape::Triangle));
    for c in p.hex().cells() {
        assert!(c.design < motifs::family_count(c.shape) as u8);
        assert_eq!(c.invert, c.depth % 2 == 1);
    }

    // probability = 0: no decomposition even with passes > 0.
    let cfg = hex_cfg(64, 2, 0.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    assert_eq!(p.hex().cells().len(), 40);
    assert!(p.hex().cells().iter().all(|c| c.depth == 0));
}

#[test]
fn hex_gpu_source_has_tiles_and_no_cpu_buffer() {
    let cfg = hex_cfg(64, 2, 1.0);
    let p = Pattern::new_gpu_source(320, 240, cfg);
    assert!(p.torus_buffer_bgra().is_empty());
    let instances = p.hex_tile_instances();
    assert!(instances.len() >= p.hex().cells().len());
    // Wrapped copies exist because top-level hexes straddle the period edges.
    assert!(instances.len() > p.hex().cells().len());
    for t in &instances {
        assert!(t.design < motifs::family_count(t.shape) as u8);
        assert!(t.rx > 0.0 && t.ry > 0.0);
    }
}

#[test]
fn hex_torus_source_matches_region_rendering() {
    let cfg = hex_cfg(64, 2, 0.8);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let full = p.torus_rgba();
    let (gw, gh) = p.grid();
    for rect in [
        Rect { x: 0, y: 0, w: gw, h: gh },
        Rect { x: 0, y: 0, w: 32, h: 32 },
        Rect { x: gw - 32, y: 0, w: 32, h: 32 },
        Rect { x: gw - 20, y: gh - 20, w: 20, h: 20 },
        Rect { x: 10, y: 10, w: 50, h: 40 },
    ] {
        let region = p.torus_rgba_rect(rect);
        let ss = crate::SS;
        let mut expected = Vec::with_capacity(region.len());
        for y in rect.y * ss..(rect.y + rect.h) * ss {
            for x in rect.x * ss..(rect.x + rect.w) * ss {
                let o = (y * gw * ss + x) * 4;
                expected.extend_from_slice(&full[o..o + 4]);
            }
        }
        assert_eq!(region, expected, "region {rect:?} differs from full torus");
    }
}

#[test]
fn hex_incremental_repaints_match_a_full_redraw() {
    let cfg = hex_cfg(96, 2, 0.85);
    let mut p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let mut canvas = p.downsample_full();
    let check = |p: &Pattern, canvas: &[u8], label: &str| {
        let full = p.downsample_full();
        let diff = canvas.iter().zip(&full).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "{label}: {diff} canvas bytes differ from a full render");
    };
    for round in 0..3 {
        let rects = p.rotate(5);
        for r in rects { p.downsample_into(&mut canvas, r); }
        check(&p, &canvas, &format!("round {round} rotate"));

        let rects = p.resorb(3);
        for r in rects { p.downsample_into(&mut canvas, r); }
        check(&p, &canvas, &format!("round {round} resorb"));

        let rects = p.mutate(4);
        for r in rects { p.downsample_into(&mut canvas, r); }
        check(&p, &canvas, &format!("round {round} mutate"));
    }
}

#[test]
fn hex_rotation_mutation_and_resorption() {
    let cfg = hex_cfg(64, 1, 1.0);
    let mut p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let before: Vec<(u8, u8, u8)> = p
        .hex()
        .cells()
        .iter()
        .map(|c| (c.shape as u8, c.design, c.design_rotation))
        .collect();
    let dirty = p.rotate(1);
    assert!(!dirty.is_empty());
    let after = p.hex().cells();
    let changed = before
        .iter()
        .zip(after)
        .filter(|(b, a)| ((b.2 + 2) % 12) == a.design_rotation)
        .count();
    assert!(changed >= 1);

    let before_designs: Vec<u8> = after.iter().map(|c| c.design).collect();
    let _ = p.mutate(20);
    let after_designs: Vec<u8> = p.hex().cells().iter().map(|c| c.design).collect();
    assert!(before_designs != after_designs);

    // Join: force probability to 0 so resorb takes the join branch, then
    // restore the parent of one decomposed group.
    let count = p.hex().cells().len();
    p.hex_mut().cfg.probability = 0.0;
    let _ = p.resorb(1);
    assert!(p.hex().cells().len() < count, "resorb should join a group");

    // Subdivide: probability 1 decomposes a top-level hex.
    let mut q = Pattern::with_seed(320, 240, hex_cfg(64, 1, 0.0), stable_seed(320, 240));
    let base_count = q.hex().cells().len();
    q.hex_mut().cfg.probability = 1.0;
    let _ = q.resorb(1);
    assert!(q.hex().cells().len() > base_count, "resorb should subdivide a cell");
}

#[test]
fn hex_debug_borders_are_drawn_for_changed_cells() {
    let mut cfg = hex_cfg(64, 1, 1.0);
    cfg.debug_tiles = true;
    let mut p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    // Initial children are not "changed" yet.
    assert!(p.changed_tile_rects().is_empty());
    let _ = p.rotate(1);
    assert!(!p.changed_tile_rects().is_empty());
    let src = p.torus_rgba();
    let has_red = src
        .chunks_exact(4)
        .any(|px| px[0] == 255 && px[1] == 0 && px[2] == 0);
    assert!(has_red, "debug border pixels missing");
}

#[test]
fn hex_design_point_uses_shape_and_design_rotation() {
    let cell = HexCell {
        cx: 10.0,
        cy: 20.0,
        rx: 30.0,
        ry: 40.0,
        shape: HexShape::Hex,
        design: 0,
        shape_rotation: 2, // 60°
        design_rotation: 4, // 120°
        invert: false,
        depth: 0,
        changed: false,
        group: 0,
        parent: None,
        group_size: 0,
    };
    assert_eq!(cell.ink_rotation(), 6);
    let p = design_point(&cell, (1.0, 0.0));
    // 180° rotation of (1,0) is (-1,0), then scaled by (30,40).
    assert!((p.0 - (10.0 - 30.0)).abs() < 1e-9);
    assert!((p.1 - 20.0).abs() < 1e-9);
    let (x0, y0, x1, y1) = cell.bounds();
    assert!(x0 < cell.cx && x1 > cell.cx && y0 < cell.cy && y1 > cell.cy);
    assert!(((x1 - cell.cx) - cell.rx * (1.0 + OVERFLOW_SCALE)).abs() < 1e-9);
}

#[test]
fn every_hex_motif_family_and_inverse_draws_ink() {
    use crate::media::hex_tile_shm;
    let fg = 0xFF00_0000u32;
    let bg = 0xFFFF_FFFFu32;
    for (gi, fam) in motifs::families().iter().enumerate() {
        let design = gi - motifs::shape_base(fam.shape);
        let (w, h, ink) =
            hex_tile_shm(fam.shape, design, 32, fg, bg, false, 0, 0);
        assert_eq!(ink.len(), w * h * 4);
        let ink_pixels = ink
            .chunks_exact(4)
            .filter(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
            .count();
        assert!(ink_pixels > 0, "{} ink is empty", fam.name);
        let (_, _, inv) =
            hex_tile_shm(fam.shape, design, 32, fg, bg, true, 0, 0);
        assert_ne!(inv, ink, "{} inverse equals ink", fam.name);
        let inv_pixels = inv
            .chunks_exact(4)
            .filter(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
            .count();
        assert!(inv_pixels > 0, "{} inverse is empty", fam.name);
    }
}
