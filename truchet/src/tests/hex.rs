use crate::config::{Config, Tiling};
use crate::hex::geometry::{
    child_cells, decomposition_fits, decompositions, design_point, inside_shape, rotate30,
    shape_polygon, shape_vertices, HexCell, HexShape, OVERFLOW_SCALE,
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
        mirror: 0,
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
    assert_eq!(motifs::HEX_MOTIF_NAMES.to_vec(), motifs::names());
    assert_eq!(motifs::HEX_MOTIF_GROUPS.concat(), motifs::hex_motif_display_order());
    assert_eq!(motifs::HEX_MOTIF_GROUPS.iter().map(|g| g.len()).collect::<Vec<_>>(), vec![6, 2, 2]);
    assert_eq!(motifs::hex_motif_index("hex-longdiv"), Some(0));
    assert_eq!(motifs::hex_motif_index("tri-threedots"), Some(9));
    assert_eq!(motifs::hex_motif_index("not-a-motif"), None);
    assert_eq!(motifs::hex_variant_name(5, false), "hex-sextopusback");
    assert_eq!(motifs::hex_variant_name(5, true), "hex-sextopusback!");
    assert_eq!(motifs::parse_hex_motif_variant("hex-sextopusback!"), Some((5, true)));
    assert_eq!(motifs::parse_hex_motif_variant("hex-sextopusback"), Some((5, false)));
    assert_eq!(motifs::parse_hex_motif_variant("!hex-sextopusback"), Some((5, true)));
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
    assert_eq!(polygons, 63);
    assert_eq!(vertices, 6855);
    assert_eq!(holes, 3);
    assert_eq!(hole_vertices, 90);

    let longdiv = motifs::family(HexShape::Hex, 0);
    assert_eq!(longdiv.ink.len(), 3);
    assert_eq!(longdiv.ink.iter().map(|p| p.exterior.len()).sum::<usize>(), 474);
    let foureyes = motifs::family(HexShape::Hex, 3);
    assert_eq!(foureyes.ink.len(), 5, "four eyes plus the arc");
    assert_eq!(foureyes.ink.iter().map(|p| p.exterior.len()).sum::<usize>(), 320);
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
fn centred_layout_pads_and_centres_the_lattice() {
    let layout = HexLayout::new_centred(320, 240, 64);
    assert_eq!(layout.r, 32.0);
    assert_eq!(layout.nx, 6);
    assert_eq!(layout.ny, 8);
    assert_eq!(layout.sx, 32.0);
    assert_eq!(layout.sy, 32.0);
    assert_eq!(layout.grid, (576, 443));
    let view = layout.centred_view(320, 240);
    assert_eq!(view, (128, 102));
    let origin = layout.centred_origin();
    assert!((origin.0 - 288.0).abs() < 1e-12);
    assert!((origin.1 - 4.0 * 3.0_f64.sqrt() * 32.0).abs() < 1e-9);
    assert!(view.0 as f64 + 160.0 - origin.0 <= 0.5);
    assert!(view.1 as f64 + 120.0 - origin.1 <= 0.5);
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
    }

    // passes = 1, probability = 1: all direct children keep the parent's
    // (non-inverted) polarity.
    let cfg = hex_cfg(64, 1, 1.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    assert!(p.hex().cells().iter().all(|c| c.depth == 1 && !c.invert));

    // passes = 2, probability = 1: depth-2 children include both flipped
    // (diamond rules, triangle-to-four) and unflipped (triangle-to-hex-and-
    // triangles) results.
    let cfg = hex_cfg(64, 2, 1.0);
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let inv_true = p.hex().cells().iter().filter(|c| c.depth == 2 && c.invert).count();
    let inv_false = p.hex().cells().iter().filter(|c| c.depth == 2 && !c.invert).count();
    assert!(inv_true > 0, "flipping rules must produce inverse grandchildren");
    assert!(inv_false > 0, "triangle-to-hex-and-triangles must keep polarity");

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
        .filter(|(b, a)| {
            let step = match a.shape {
                HexShape::Hex => 2,
                HexShape::Diamond => 6,
                HexShape::Triangle => 4,
            };
            ((b.2 + step) % 12) == a.design_rotation
        })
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
fn hex_rotation_keeps_inverse_base_aligned() {
    let cfg = hex_cfg(96, 2, 0.9);
    let mut p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    for _ in 0..20 {
        let _ = p.rotate(20);
        for cell in p.hex().cells() {
            let allowed = motifs::design_rotations(cell.shape, cell.design);
            assert!(
                allowed.contains(&cell.design_rotation),
                "{:?} design {} has invalid design rotation {}",
                cell.shape,
                cell.design,
                cell.design_rotation
            );
            // The rotated ink + inverse must still partition the rotated cell
            // shape (the inverse base stays aligned with its vertices).
            let ink = motifs::polygons(cell.shape, cell.design, false);
            let inv = motifs::polygons(cell.shape, cell.design, true);
            let mut checked = 0usize;
            let mut uncovered = 0usize;
            let mut state = 0x1234_5678u64;
            for _ in 0..60 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let qx = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0;
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let qy = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0;
                let sp = rotate30((qx, qy), (12 - cell.shape_rotation) % 12);
                if !inside_shape(cell.shape, sp) {
                    continue;
                }
                let dp = rotate30((qx, qy), (12 - cell.ink_rotation()) % 12);
                checked += 1;
                if !polygons_cover(dp, ink) && !polygons_cover(dp, inv) {
                    uncovered += 1;
                }
            }
            assert!(checked > 10);
            assert!(
                uncovered * 20 <= checked,
                "{:?} design {} rotation {} left {uncovered}/{checked} samples uncovered",
                cell.shape,
                cell.design,
                cell.design_rotation
            );
        }
    }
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
        mirror: 0,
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

#[test]
fn hex_overhang_is_preserved_and_holes_do_not_paint() {
    use crate::hex::draw::draw_design;
    use crate::hex::geometry::HexCell;
    use crate::raster::Clip;
    use crate::media::hex_tile_shm;

    // `hex-shortdiv` has dots centred on the hex edges at radius √3/2 and
    // radius 1/6, so each dot intentionally overhangs its cell to 1.033.
    let radius = 64usize;
    let fg = 0xFF00_0000u32;
    let bg = 0xFFFF_FFFFu32;
    let (w, h, shm) = hex_tile_shm(HexShape::Hex, 1, radius, fg, bg, false, 0, 0);
    assert_eq!((w, h), (208, 208));
    let cx = w / 2;
    let cy = h / 2;
    let px = |x: usize, y: usize| {
        let o = (y * w + x) * 4;
        (shm[o], shm[o + 1], shm[o + 2])
    };
    // 0.95R lies outside the hex edge (apothem 0.866R) but inside the dot.
    let overhang_y = cy + (0.95 * radius as f64) as usize;
    assert_eq!(px(cx, overhang_y), (0, 0, 0), "edge dot was clipped to the hex cell");
    // 1.2R is outside the dot (1.033R) and must be background.
    let outside_y = cy + (1.2 * radius as f64) as usize;
    assert_eq!(px(cx, outside_y), (255, 255, 255));

    // Holes are transparent in the ink overlay: drawing the donut ink over
    // existing ink must not paint background into its hole.
    let w = 200usize;
    let h = 200usize;
    let mut buf = vec![fg; w * crate::SS * h * crate::SS];
    let cell = HexCell {
        cx: 100.0,
        cy: 100.0,
        rx: 64.0,
        ry: 64.0,
        shape: HexShape::Hex,
        design: 2, // hex-sixdotsdonut, central donut hole
        shape_rotation: 0,
        design_rotation: 0,
        mirror: 0,
        invert: false,
        depth: 0,
        changed: false,
        group: 0,
        parent: None,
        group_size: 0,
    };
    let clip = Clip {
        x0: 0,
        y0: 0,
        x1: w * crate::SS,
        y1: h * crate::SS,
    };
    draw_design(&mut buf, w, h, &cell, 0.0, 0.0, fg, clip);
    let o = (100 * crate::SS) * (w * crate::SS) + 100 * crate::SS;
    assert_eq!(buf[o], fg, "the donut hole must stay transparent");
}

fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-12 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    let cx = a.0 + t * dx;
    let cy = a.1 + t * dy;
    (p.0 - cx).hypot(p.1 - cy)
}

#[test]
fn hex_outline_follows_notional_boundaries_only() {
    let mut cfg = hex_cfg(64, 0, 0.0);
    cfg.outline_hex_tiles = true;
    cfg.fg = 0xFF00_0000;
    cfg.bg = 0xFFFF_FFFF;
    let p = Pattern::with_seed(200, 130, cfg, stable_seed(200, 130));
    let (gw, gh) = p.grid();
    let cells = p.hex().cells();
    let polys: Vec<Vec<(f64, f64)>> = cells.iter().map(shape_polygon).collect();
    let src = p.hex().periodic_source();
    let cw = gw * crate::SS;
    let ch = gh * crate::SS;
    let mut red = 0usize;
    for sy in 0..ch {
        for sx in 0..cw {
            if src[sy * cw + sx] != 0xFFFF_0000 {
                continue;
            }
            red += 1;
            let px = (sx as f64 + 0.5) / crate::SS as f64;
            let py = (sy as f64 + 0.5) / crate::SS as f64;
            let mut best = f64::MAX;
            for poly in &polys {
                let xmin = poly.iter().map(|p| p.0).fold(f64::MAX, f64::min);
                let xmax = poly.iter().map(|p| p.0).fold(f64::MIN, f64::max);
                let ymin = poly.iter().map(|p| p.1).fold(f64::MAX, f64::min);
                let ymax = poly.iter().map(|p| p.1).fold(f64::MIN, f64::max);
                for dx in [-(gw as f64), 0.0, gw as f64] {
                    for dy in [-(gh as f64), 0.0, gh as f64] {
                        if px < xmin + dx - 2.0
                            || px > xmax + dx + 2.0
                            || py < ymin + dy - 2.0
                            || py > ymax + dy + 2.0
                        {
                            continue;
                        }
                        for i in 0..poly.len() {
                            let a = (poly[i].0 + dx, poly[i].1 + dy);
                            let b = (poly[(i + 1) % poly.len()].0 + dx,
                                     poly[(i + 1) % poly.len()].1 + dy);
                            best = best.min(point_segment_distance((px, py), a, b));
                        }
                    }
                }
                if best <= 1.0 {
                    break;
                }
            }
            assert!(
                best <= 2.0,
                "outline pixel ({sx},{sy}) is {best:.2}px from any cell boundary"
            );
            assert!(
                best >= 0.2,
                "outline pixel ({sx},{sy}) is not inset from the cell boundary ({best:.2}px)"
            );
        }
    }
    assert!(red > 0, "no red outline pixels were drawn");

    // The centres of top-level hexagons must not be outlined.
    for cell in cells {
        let sx = (cell.cx * crate::SS as f64) as usize;
        let sy = (cell.cy * crate::SS as f64) as usize;
        let px = src[sy.min(ch - 1) * cw + sx.min(cw - 1)];
        assert_ne!(px, 0xFFFF_0000, "cell centre ({},{}) was outlined", cell.cx, cell.cy);
    }
}

#[test]
fn hex_outline_draws_inverted_cells_blue() {
    let mut cfg = hex_cfg(64, 2, 1.0);
    cfg.outline_hex_tiles = true;
    let p = Pattern::with_seed(200, 130, cfg, stable_seed(200, 130));
    let src = p.hex().periodic_source();
    let has_invert = p.hex().cells().iter().any(|c| c.invert);
    let has_non_invert = p.hex().cells().iter().any(|c| !c.invert);
    assert!(has_invert && has_non_invert);
    let red = src.iter().filter(|&&c| c == 0xFFFF_0000).count();
    let blue = src.iter().filter(|&&c| c == 0xFF00_00FF).count();
    assert!(red > 0, "no red outline pixels for non-inverted cells");
    assert!(blue > 0, "no blue outline pixels for inverted cells");
}

#[test]
fn decomposition_rules_have_expected_child_polarity() {
    let expected = [
        ("hex-to-diamonds", false),
        ("hex-to-triangles", false),
        ("diamond-to-triangles", false),
        ("diamond-to-hex-and-triangles", true),
        ("triangle-to-four-triangles", true),
        ("triangle-to-hex-and-triangles", false),
    ];
    let mut seen = 0;
    for shape in [HexShape::Hex, HexShape::Diamond, HexShape::Triangle] {
        for rule in decompositions(shape) {
            let (_, want_flip) = expected
                .iter()
                .find(|(n, _)| *n == rule.name)
                .unwrap_or_else(|| panic!("unexpected decomposition {}", rule.name));
            assert_eq!(rule.invert_children, *want_flip, "{}", rule.name);
            seen += 1;
            for parent_invert in [false, true] {
                let mut parent = synthetic_cell(shape);
                parent.invert = parent_invert;
                parent.rx = 100.0;
                parent.ry = 100.0;
                let children = child_cells(&parent, rule, 1);
                for child in &children {
                    assert_eq!(
                        child.invert,
                        parent_invert ^ *want_flip,
                        "{} child polarity (parent invert {parent_invert})",
                        rule.name
                    );
                }
            }
        }
    }
    assert_eq!(seen, 6);
}

#[test]
fn single_decomposition_children_render_non_inverted() {
    let mut cfg = hex_cfg(128, 1, 1.0);
    cfg.fg = 0xFFFF_FFFF;
    cfg.bg = 0xFF00_0000;
    let p = Pattern::with_seed(400, 300, cfg, stable_seed(400, 300));
    let cells = p.hex().cells();
    assert!(!cells.is_empty());
    assert!(
        cells.iter().all(|c| c.depth == 1 && !c.invert),
        "direct children of a top-level hex must not be inverted"
    );
    let (gw, gh) = p.grid();
    let src = p.hex().periodic_source();
    let cw = gw * crate::SS;
    let ch = gh * crate::SS;
    let mut checked = 0usize;
    let mut violations = 0usize;
    for cell in cells {
        let ink = motifs::polygons(cell.shape, cell.design, false);
        let inv = motifs::polygons(cell.shape, cell.design, true);
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..400 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let qx = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0;
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let qy = ((state >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0;
            let sp = rotate30((qx, qy), (12 - cell.shape_rotation) % 12);
            if !inside_shape(cell.shape, sp) {
                continue;
            }
            let dp = rotate30((qx, qy), (12 - cell.ink_rotation()) % 12);
            if !polygons_cover(dp, ink) {
                continue;
            }
            let mut min_dist = f64::MAX;
            for poly in ink.iter().chain(inv.iter()) {
                let ring = poly.exterior;
                for i in 0..ring.len() {
                    min_dist = min_dist.min(point_segment_distance(
                        dp,
                        ring[i],
                        ring[(i + 1) % ring.len()],
                    ));
                }
            }
            if min_dist < 0.03 {
                continue;
            }
            let px = ((cell.cx + qx * cell.rx) * crate::SS as f64).round() as isize;
            let py = ((cell.cy + qy * cell.ry) * crate::SS as f64).round() as isize;
            if px < 0 || py < 0 || px >= cw as isize || py >= ch as isize {
                continue;
            }
            checked += 1;
            if src[py as usize * cw + px as usize] != 0xFFFF_FFFF {
                violations += 1;
            }
        }
    }
    assert!(checked > 1000, "too few ink samples: {checked}");
    assert_eq!(violations, 0, "{violations} expected ink pixels were not drawn");
}

fn polygons_cover(p: (f64, f64), polys: &[motifs::HexPolygon]) -> bool {
    polys.iter().any(|poly| {
        inside(p, poly.exterior) && !poly.holes.iter().any(|h| inside(p, h))
    })
}

#[test]
fn decoration_circles_are_at_midpoints_or_corners_with_expected_diameters() {
    use crate::hex::decorations::{cell_decorations, decoration_radius_normalized, CircleDecoration};
    use crate::hex::geometry::{shape_vertices, SQRT3_2};
    let radius = 100.0;
    for shape in [HexShape::Hex, HexShape::Diamond, HexShape::Triangle] {
        let mut cell = synthetic_cell(shape);
        cell.cx = 50.0;
        cell.cy = 60.0;
        cell.rx = radius;
        cell.ry = radius;
        let mid_radius = 3.0_f64.sqrt() / 6.0;
        let expected_norm = match shape {
            HexShape::Hex => 1.0 / 6.0,
            HexShape::Diamond => 1.0 / 6.0,
            HexShape::Triangle => mid_radius,
        };
        assert!((decoration_radius_normalized(shape, false) - expected_norm).abs() < 1e-12);
        assert!(
            (decoration_radius_normalized(shape, true) - expected_norm * 2.0).abs() < 1e-12,
            "inverse decoration radius must be double the ink radius"
        );

        let verts = shape_vertices(shape);
        cell.invert = false;
        let decos = cell_decorations(&cell);
        assert_eq!(decos.len(), verts.len());
        for (i, d) in decos.iter().enumerate() {
            let a = verts[i];
            let b = verts[(i + 1) % verts.len()];
            let mx = (a.0 + b.0) / 2.0;
            let my = (a.1 + b.1) / 2.0;
            assert!((d.x - (50.0 + mx * radius)).abs() < 1e-9);
            assert!((d.y - (60.0 + my * radius)).abs() < 1e-9);
            assert!((d.radius - expected_norm * radius).abs() < 1e-9);
        }

        cell.invert = true;
        let inv = cell_decorations(&cell);
        assert_eq!(inv.len(), verts.len());
        for (i, d) in inv.iter().enumerate() {
            let v = verts[i];
            assert!((d.x - (50.0 + v.0 * radius)).abs() < 1e-9);
            assert!((d.y - (60.0 + v.1 * radius)).abs() < 1e-9);
            assert!((d.radius - expected_norm * 2.0 * radius).abs() < 1e-9);
            assert!((d.diameter() - d.radius * 2.0).abs() < 1e-12);
        }
        let _ = CircleDecoration { x: 0.0, y: 0.0, radius: 0.0 };
        let _ = SQRT3_2;
    }
}

#[test]
fn decoration_set_rejects_circles_of_different_diameters_at_one_place() {
    use crate::hex::decorations::{DecorationSet, CircleDecoration};
    let mut set = DecorationSet::new((1000, 1000));
    set.add_decoration(CircleDecoration { x: 100.0, y: 100.0, radius: 10.0 });
    assert_eq!(set.len(), 1);

    // Same centre and radius is allowed (coincident circles).
    assert!(!set.has_conflict_for_test(CircleDecoration { x: 100.0, y: 100.0, radius: 10.0 }));
    // Same centre, different radius is rejected.
    assert!(set.has_conflict_for_test(CircleDecoration { x: 100.0, y: 100.0, radius: 20.0 }));
    // Different centre, different radius is fine.
    assert!(!set.has_conflict_for_test(CircleDecoration { x: 150.0, y: 100.0, radius: 20.0 }));
    // Torus wrap: -900 is equivalent to 100 in a 1000px period.
    assert!(set.has_conflict_for_test(CircleDecoration { x: -900.0, y: 100.0, radius: 20.0 }));

    set.remove_decoration(CircleDecoration { x: 100.0, y: 100.0, radius: 10.0 });
    assert_eq!(set.len(), 0);
    assert!(!set.has_conflict_for_test(CircleDecoration { x: 100.0, y: 100.0, radius: 20.0 }));
}

#[test]
fn decoration_set_filters_triangle_decompositions() {
    use crate::hex::decorations::DecorationSet;
    // A non-inverted parent triangle of circumradius 100 with a neighbour
    // circle at one of its edge midpoints, using the parent's ink diameter.
    let mut parent = synthetic_cell(HexShape::Triangle);
    parent.rx = 100.0;
    parent.ry = 100.0;
    let parent_rad = crate::hex::decorations::decoration_radius_normalized(HexShape::Triangle, false) * 100.0;
    let edge_mid = (
        (crate::hex::geometry::shape_vertices(HexShape::Triangle)[0].0
            + crate::hex::geometry::shape_vertices(HexShape::Triangle)[1].0) / 2.0,
        (crate::hex::geometry::shape_vertices(HexShape::Triangle)[0].1
            + crate::hex::geometry::shape_vertices(HexShape::Triangle)[1].1) / 2.0,
    );
    let mut set = DecorationSet::new((1000, 1000));
    set.add_decoration(crate::hex::decorations::CircleDecoration {
        x: edge_mid.0 * 100.0,
        y: edge_mid.1 * 100.0,
        radius: parent_rad,
    });
    let rules = decompositions(HexShape::Triangle);
    let four = rules.iter().find(|r| r.name == "triangle-to-four-triangles").unwrap();
    let hex3 = rules.iter().find(|r| r.name == "triangle-to-hex-and-triangles").unwrap();
    let trial4 = child_cells(&parent, four, 0);
    let trial_h3 = child_cells(&parent, hex3, 0);
    assert!(
        !set.conflicts_with_cells(&trial4),
        "triangle-to-four-triangles keeps the parent edge diameter"
    );
    assert!(
        set.conflicts_with_cells(&trial_h3),
        "triangle-to-hex-and-triangles shrinks the edge circle diameter"
    );
}

#[test]
fn generated_hex_patterns_have_no_decoration_diameter_conflicts() {
    use crate::hex::decorations::DecorationSet;
    for (base, passes, probability) in [(64, 3, 1.0), (96, 3, 0.9), (128, 2, 0.8)] {
        let p = Pattern::with_seed(
            320,
            240,
            hex_cfg(base, passes, probability),
            stable_seed(320, 240),
        );
        let check = |p: &Pattern| {
            let mut set = DecorationSet::new(p.grid());
            for cell in p.hex().cells() {
                assert!(
                    !set.conflicts_with_cell(cell),
                    "decoration diameter conflict at depth {} {:?}",
                    cell.depth,
                    cell.shape
                );
                set.add_cell(cell);
            }
            assert!(set.len() > 0);
        };
        let mut p = p;
        check(&p);
        for _ in 0..10 {
            let _ = p.resorb(10);
        }
        check(&p);
    }
}

fn check_tri_mirror_orbits(p: &Pattern, sym: &crate::hex::symmetry::TriMirrorSymmetry) {
    use std::collections::HashMap;
    let cells = p.hex().cells();
    let mut orbits: HashMap<(i64, i64, u8, usize), Vec<(crate::hex::HexCell, crate::hex::SymElement)>> =
        HashMap::new();
    let (gw, gh) = (p.grid().0 as f64, p.grid().1 as f64);
    let (vx, vy) = p.view();
    let (sw, sh) = (p.width() as f64, p.height() as f64);
    for cell in cells {
        let wrapped = (cell.cx.rem_euclid(gw), cell.cy.rem_euclid(gh));
        // Cells on the far side of the torus seam are outside the screen
        // (padding); the rounded torus period can shift them by a subpixel
        // relative to the true lattice period, so only check visible cells.
        if wrapped.0 < vx as f64
            || wrapped.0 > vx as f64 + sw
            || wrapped.1 < vy as f64
            || wrapped.1 > vy as f64 + sh
        {
            continue;
        }
        let (q, g) = sym.fold(wrapped);
        let key = (
            (q.0 * 100.0).round() as i64,
            (q.1 * 100.0).round() as i64,
            cell.shape.as_u8(),
            cell.depth,
        );
        orbits.entry(key).or_default().push((*cell, g));
    }
    assert!(!orbits.is_empty());
    for (key, members) in orbits {
        let (first, g0) = members[0];
        let source_first =
            crate::hex::symmetry::inverse_angle(first.ink_rotation(), g0);
        for (cell, g) in members {
            assert_eq!(cell.shape, first.shape, "orbit {key:?}");
            assert_eq!(cell.invert, first.invert, "orbit {key:?}");
            assert_eq!(cell.design, first.design, "orbit {key:?}");
            assert!(
                motifs::design_rotations(cell.shape, cell.design).contains(&cell.design_rotation),
                "orbit {key:?}: {:?} design {} has non-symmetry rotation {}",
                cell.shape,
                cell.design,
                cell.design_rotation
            );
            assert_eq!(
                cell.mirror,
                if g.reflection { 1 } else { 0 },
                "orbit {key:?}"
            );
            let source_ink = crate::hex::symmetry::inverse_angle(cell.ink_rotation(), g);
            assert_eq!(
                source_ink, source_first,
                "orbit {key:?}: cell=({:.2},{:.2}) shape_rot={} design={} design_rot={} g={:?} first=({:.2},{:.2}) srot={} d={} drot={} g0={:?}",
                cell.cx, cell.cy, cell.shape_rotation, cell.design, cell.design_rotation, g,
                first.cx, first.cy, first.shape_rotation, first.design, first.design_rotation, g0
            );
        }
    }
}

#[test]
fn tri_mirror_builds_a_symmetric_hexagon() {
    let cfg = Config {
        base: 96,
        passes: 2,
        probability: 0.8,
        subdivision_strategy: crate::SubdivisionStrategy::TriMirror,
        tiling: Tiling::HexagonalCarlsonSmith,
        ..Config::default()
    };
    let (w, h) = (320usize, 240usize);
    let p = Pattern::with_seed(w, h, cfg, stable_seed(w, h));
    assert_eq!(p.config().subdivision_strategy, crate::SubdivisionStrategy::TriMirror);
    assert_eq!(p.tiling(), Tiling::HexagonalCarlsonSmith);
    let origin = p.hex().layout.centred_origin();
    let sym = crate::hex::symmetry::TriMirrorSymmetry {
        center: origin,
        radius: w as f64 / 2.0,
    };
    assert_ne!(p.view(), (0, 0), "tri-mirror centres the lattice on screen");
    assert!(p.hex().cells().iter().any(|c| c.depth > 0));
    // Decompositions are only made from parent cells whose centres lie inside
    // the hexagon of radius w/2.
    for c in p.hex().cells() {
        if let Some(parent) = c.parent {
            if c.depth >= 1 {
                // The immediate parent of a depth-1 cell is the top-level hex;
                // deeper parents were created inside an already-admitted parent.
                if parent.depth == 0 {
                    assert!(
                        sym.contains((parent.cx, parent.cy)),
                        "decomposed parent outside hexagon: ({},{})",
                        parent.cx,
                        parent.cy
                    );
                }
            }
        }
    }
    check_tri_mirror_orbits(&p, &sym);
}

#[test]
fn tri_mirror_animations_preserve_symmetry() {
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.8,
        subdivision_strategy: crate::SubdivisionStrategy::TriMirror,
        tiling: Tiling::HexagonalCarlsonSmith,
        ..Config::default()
    };
    let (w, h) = (200usize, 130usize);
    let mut p = Pattern::with_seed(w, h, cfg, stable_seed(w, h));
    let origin = p.hex().layout.centred_origin();
    let sym = crate::hex::symmetry::TriMirrorSymmetry {
        center: origin,
        radius: w as f64 / 2.0,
    };
    check_tri_mirror_orbits(&p, &sym);
    for _ in 0..5 {
        let _ = p.rotate(5);
        check_tri_mirror_orbits(&p, &sym);
        let _ = p.mutate(5);
        check_tri_mirror_orbits(&p, &sym);
        let _ = p.resorb(5);
        check_tri_mirror_orbits(&p, &sym);
    }
}

#[test]
fn hex_design_mirror_flag_reflects_local_design() {
    use crate::hex::geometry::HexCell;
    let base = HexCell {
        cx: 100.0,
        cy: 100.0,
        rx: 60.0,
        ry: 60.0,
        shape: HexShape::Hex,
        design: 3, // hex-foureyes, asymmetric
        shape_rotation: 2,
        design_rotation: 2,
        mirror: 0,
        invert: false,
        depth: 0,
        changed: false,
        group: 0,
        parent: None,
        group_size: 0,
    };
    let mirrored = HexCell { mirror: 1, ..base };
    for &p in &[(0.3, 0.4), (-0.2, 0.5), (0.7, -0.1)] {
        let a = design_point(&mirrored, p);
        let b = design_point(&base, (p.0, -p.1));
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    }
}

#[test]
fn tri_mirror_radius_decomposes_all_tiles_then_adds_rings() {
    use crate::SubdivisionStrategy;
    let (w, h) = (200usize, 130usize);
    let make = |radius: f64, probability: f64| {
        Config {
            base: 64,
            passes: 1,
            probability,
            subdivision_strategy: SubdivisionStrategy::TriMirrorRadius,
            tri_mirror_radius: radius,
            tiling: Tiling::HexagonalCarlsonSmith,
            ..Config::default()
        }
    };
    let p = Pattern::with_seed(w, h, make(0.5, 0.0), stable_seed(w, h));
    let cells = p.hex().cells();
    assert!(!cells.is_empty());
    assert!(cells.iter().all(|c| c.depth >= 1), "all tiles must be decomposed passes times");
    assert!(cells.iter().any(|c| c.depth > 1), "radius rings must add extra decomposition");

    let origin = p.hex().layout.centred_origin();
    let sym = crate::hex::symmetry::TriMirrorSymmetry {
        center: origin,
        radius: w as f64 / 2.0,
    };
    check_tri_mirror_orbits(&p, &sym);

    // Every tile still at depth 1 must have at least one corner within the
    // first ring radius (otherwise it should have been decomposed at ring 1).
    let step = 0.5 * 64.0;
    for cell in cells.iter().filter(|c| c.depth == 1) {
        let poly = shape_polygon(cell);
        let near = poly.iter().any(|&pt| {
            let dx = pt.0 - origin.0;
            let dy = pt.1 - origin.1;
            (dx * dx + dy * dy).sqrt() <= step + 1e-6
        });
        assert!(near, "depth-1 cell fully outside the first ring: ({},{})", cell.cx, cell.cy);
    }

    // The base decomposition ignores probability for this strategy: same seed
    // gives the same cell count for probability 0 and 1.
    let pa = Pattern::with_seed(w, h, make(0.5, 0.0), stable_seed(w, h));
    let pb = Pattern::with_seed(w, h, make(0.5, 1.0), stable_seed(w, h));
    assert_eq!(pa.hex().cells().len(), pb.hex().cells().len());

    // Smaller radius spacing produces more rings/cells than a larger one.
    let p_small = Pattern::with_seed(w, h, make(0.25, 0.5), stable_seed(w, h));
    let p_large = Pattern::with_seed(w, h, make(2.0, 0.5), stable_seed(w, h));
    assert!(p_small.hex().cells().len() > p_large.hex().cells().len());
}

#[test]
fn tri_mirror_radius_config_round_trips() {
    // Config::default value and clamping helpers
    assert_eq!(crate::config::Config::default().tri_mirror_radius, 4.0);
    assert_eq!(crate::config::DEFAULT_TRI_MIRROR_RADIUS, 4.0);
    assert_eq!(crate::config::clamp_tri_mirror_radius(0.01), 0.25);
    assert_eq!(crate::config::clamp_tri_mirror_radius(99.0), 16.0);
    assert_eq!(crate::config::clamp_tri_mirror_radius(f64::NAN), 4.0);
}

#[test]
fn hex_regular_and_inverse_exclusions_are_separate() {
    use crate::hex::motifs::{hex_motif_index, HEX_MOTIF_NAMES};
    // Exclude regular tri-threedots only. Depth-1 cells are all non-inverted
    // triangles or diamonds, so no triangle may use design 1.
    let tri_index = hex_motif_index("tri-threedots").unwrap();
    let mut cfg = hex_cfg(64, 1, 1.0);
    cfg.hex_excluded = 1u16 << tri_index;
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    assert!(p
        .hex()
        .cells()
        .iter()
        .filter(|c| c.shape == HexShape::Triangle)
        .all(|c| c.design != 1));

    // Exclude inverse tri-threedots only. At depth 2 there are inverted
    // triangles; they must avoid design 1, while non-inverted triangles may
    // still use it.
    let mut cfg = hex_cfg(64, 2, 1.0);
    cfg.hex_excluded_inverse = 1u16 << tri_index;
    let p = Pattern::with_seed(320, 240, cfg, stable_seed(320, 240));
    let inverted: Vec<_> = p
        .hex()
        .cells()
        .iter()
        .filter(|c| c.invert && c.shape == HexShape::Triangle)
        .collect();
    assert!(!inverted.is_empty());
    assert!(inverted.iter().all(|c| c.design != 1));
    let non_inverted: Vec<_> = p
        .hex()
        .cells()
        .iter()
        .filter(|c| !c.invert && c.shape == HexShape::Triangle)
        .collect();
    assert!(!non_inverted.is_empty());
    assert!(
        non_inverted.iter().any(|c| c.design == 1),
        "regular tri-threedots should still be allowed"
    );
    let _ = HEX_MOTIF_NAMES;
}
