use crate::config::{Config, MappingChain, MappingSpec};
use crate::motifs::CARLSON_MOTIFS;
use crate::pattern::Pattern;
use crate::raster::{overflow_margin, Clip};
use crate::tiles::{draw_tile_offset, MIRROR_X, MIRROR_Y};
use crate::warp::{warp_image, WarpMips};
use crate::SS;


/// Deterministic pattern for tests (reproduces the old fixed seed).
fn test_pattern(w: usize, h: usize, cfg: Config) -> Pattern {
    Pattern::with_seed(w, h, cfg, crate::rng::stable_seed(w, h))
}

/// Shape mutation: tiles keep position/size but picked ones get a random
/// *different* allowed motif; excluded motifs never appear.
#[test]
fn shape_mutations_replace_motifs_within_allowed_set() {
    let excluded = 1u16 << 9; // "+"
    let mut pattern = test_pattern(
        1920,
        1080,
        Config {
            excluded,
            ..Config::default()
        },
    );
    let before: Vec<(usize, usize, usize, u8, u8)> = pattern
        .square()
        .tiles
        .iter()
        .map(|t| (t.x, t.y, t.depth, t.motif, t.rot))
        .collect();
    let dirty = pattern.mutate(300);
    assert!(!dirty.is_empty(), "mutations should produce dirty rects");
    let mut changed = 0;
    for (t, b) in pattern.square().tiles.iter().zip(&before) {
        // Position, size and rotation are untouched; only the motif moves.
        assert_eq!((t.x, t.y, t.depth, t.rot), (b.0, b.1, b.2, b.4));
        assert!(t.motif < CARLSON_MOTIFS.len() as u8);
        assert_ne!(t.motif, 9, "excluded motif must never appear");
        if t.motif != b.3 {
            changed += 1;
        } else {
            // Unpicked tiles keep their motif entirely.
            assert_eq!(t.motif, b.3);
        }
    }
    assert!(changed > 0, "at least one tile should be mutated");
}

/// Many mutations never introduce an excluded motif.
#[test]
fn shape_mutations_respect_exclusions_over_time() {
    let excluded = (1u16 << 9) | (1u16 << 4); // "+" and "-"
    let mut pattern = test_pattern(
        1920,
        1080,
        Config {
            excluded,
            excluded_inverse: excluded,
            ..Config::default()
        },
    );
    for _ in 0..20 {
        pattern.mutate(200);
        for t in &pattern.square().tiles {
            assert!(t.motif < CARLSON_MOTIFS.len() as u8);
            assert_ne!(t.motif, 9);
            assert_ne!(t.motif, 4);
        }
    }
}

#[test]
fn live_pattern_honors_exclusions() {
    let excluded = (1u16 << 4) | (1u16 << 9); // "-" and "+"
    let mut pattern = test_pattern(
        1920,
        1080,
        Config {
            excluded,
            excluded_inverse: excluded,
            ..Config::default()
        },
    );
    for _ in 0..3 {
        assert!(pattern.square().tiles.iter().all(|t| t.motif != 4 && t.motif != 9));
        pattern.resorb(200);
    }
}

#[test]
fn live_pattern_uses_all_allowed_motifs() {
    use crate::motifs::{BLANK_MOTIF_BIT, BLANK_MOTIF_INDEX, BLANK_MOTIF_NAME};
    // Default: "+" and "+!" (index 9) are excluded and all other 15 motifs
    // (including the blank 0) appear in both polarities.
    let mut pattern = test_pattern(1920, 1080, Config::default());
    let motifs_by_polarity = |p: &Pattern| {
        let regular: std::collections::HashSet<u8> = p
            .square()
            .tiles
            .iter()
            .filter(|t| t.depth % 2 == 0)
            .map(|t| t.motif)
            .collect();
        let inverse: std::collections::HashSet<u8> = p
            .square()
            .tiles
            .iter()
            .filter(|t| t.depth % 2 == 1)
            .map(|t| t.motif)
            .collect();
        (regular, inverse)
    };
    let (regular, inverse) = motifs_by_polarity(&pattern);
    assert_eq!(regular.len(), CARLSON_MOTIFS.len() - 1);
    assert_eq!(inverse.len(), CARLSON_MOTIFS.len() - 1);
    assert!(!regular.contains(&9), "\"+\" is excluded by default");
    assert!(!inverse.contains(&9), "\"+!\" is excluded by default");
    assert!(regular.contains(&(BLANK_MOTIF_INDEX as u8)));
    assert!(inverse.contains(&(BLANK_MOTIF_INDEX as u8)));

    // Animation keeps dealing from the same shuffled decks.
    pattern.resorb(200);
    let (regular, inverse) = motifs_by_polarity(&pattern);
    assert_eq!(regular.len(), CARLSON_MOTIFS.len() - 1);
    assert_eq!(inverse.len(), CARLSON_MOTIFS.len() - 1);
    assert!(!regular.contains(&9));
    assert!(!inverse.contains(&9));
    assert!(regular.contains(&(BLANK_MOTIF_INDEX as u8)));
    assert!(inverse.contains(&(BLANK_MOTIF_INDEX as u8)));

    // Excluding the blank motif in both polarities gives all 15 Carlson motifs.
    let pattern = test_pattern(
        1920,
        1080,
        Config {
            excluded: BLANK_MOTIF_BIT,
            excluded_inverse: BLANK_MOTIF_BIT,
            ..Config::default()
        },
    );
    let (regular, inverse) = motifs_by_polarity(&pattern);
    assert_eq!(regular.len(), CARLSON_MOTIFS.len() - 1);
    assert_eq!(inverse.len(), CARLSON_MOTIFS.len() - 1);
    assert!(regular.contains(&9));
    assert!(inverse.contains(&9));
    assert!(!regular.contains(&(BLANK_MOTIF_INDEX as u8)));
    assert!(!inverse.contains(&(BLANK_MOTIF_INDEX as u8)));
    let _ = BLANK_MOTIF_NAME;

    // No exclusions: all 16 motifs appear.
    let pattern = test_pattern(
        1920,
        1080,
        Config {
            excluded: 0,
            excluded_inverse: 0,
            ..Config::default()
        },
    );
    let (regular, inverse) = motifs_by_polarity(&pattern);
    assert_eq!(regular.len(), CARLSON_MOTIFS.len());
    assert_eq!(inverse.len(), CARLSON_MOTIFS.len());
}

#[test]
fn square_inverse_exclusions_are_separate() {
    // Regular "+" excluded, inverse "+!" allowed.
    let cfg = Config {
        base: 128,
        passes: 1,
        probability: 0.5,
        subdivision_strategy: crate::SubdivisionStrategy::None,
        excluded: 1u16 << 9,
        excluded_inverse: 0,
        ..Config::default()
    };
    let p = test_pattern(1024, 768, cfg);
    assert!(p
        .square()
        .tiles
        .iter()
        .filter(|t| t.depth == 0)
        .all(|t| t.motif != 9));
    assert!(p
        .square()
        .tiles
        .iter()
        .filter(|t| t.depth == 1)
        .any(|t| t.motif == 9));

    // Inverse "+!" excluded, regular "+" allowed.
    let cfg = Config {
        base: 128,
        passes: 1,
        probability: 0.5,
        subdivision_strategy: crate::SubdivisionStrategy::None,
        excluded: 0,
        excluded_inverse: 1u16 << 9,
        ..Config::default()
    };
    let p = test_pattern(1024, 768, cfg);
    assert!(p
        .square()
        .tiles
        .iter()
        .filter(|t| t.depth == 0)
        .any(|t| t.motif == 9));
    assert!(p
        .square()
        .tiles
        .iter()
        .filter(|t| t.depth == 1)
        .all(|t| t.motif != 9));
}

/// Incremental dirty-rect repaints must reproduce a full redraw exactly;
/// otherwise stale/missing regions show up as artifacts over time. Checked
/// for the plain, radial and mirrored (symmetric) subdivision strategies.
#[test]
fn incremental_repaints_match_a_full_redraw() {
    use crate::SubdivisionStrategy;
    for strategy in [
        SubdivisionStrategy::RadiusInv,
        SubdivisionStrategy::SymmetricIn,
        SubdivisionStrategy::SymmetricOut,
    ] {
        // The live daemon's settings: dense subdivision, radial strategy,
        // one motif excluded, with all three animations running.
        let cfg = Config {
            base: 128,
            passes: 2,
            probability: 0.96,
            subdivision_strategy: strategy,
            fg: 0xFF2E3440,
            bg: 0xFF3B4252,
            debug_tiles: false,
            excluded: 1 << 9,
            ..Config::default()
        };
        let (w, h) = (1024, 768);
        let mut p = test_pattern(w, h, cfg);
        let mut canvas = p.downsample_full();

        // Compare the shadow canvas with a full render after one op's rects
        // have been applied to it.
        let check = |p: &Pattern, canvas: &[u8], label: &str| {
            let full = p.downsample_full();
            let diff = canvas.iter().zip(&full).filter(|(a, b)| a != b).count();
            assert_eq!(diff, 0, "{label}: {diff} canvas bytes differ from a full render");
        };

        for round in 0..3 {
            let rects = p.rotate(10);
            for r in rects { p.downsample_into(&mut canvas, r); }
            check(&p, &canvas, &format!("{strategy:?} round {round} rotate"));

            let rects = p.resorb(5);
            for r in rects { p.downsample_into(&mut canvas, r); }
            check(&p, &canvas, &format!("{strategy:?} round {round} resorb"));

            let rects = p.mutate(6);
            for r in rects { p.downsample_into(&mut canvas, r); }
            check(&p, &canvas, &format!("{strategy:?} round {round} mutate"));
        }
    }
}

/// Timing probe for the hyperbolic pipeline (run manually with
/// --ignored --nocapture to profile).
#[test]
#[ignore]
fn profile_hyperbolic_pipeline() {
    profile_warp(crate::Mapping::Hyperbolic);
}

/// Timing probe for the gravity pipeline (run manually with --ignored
/// --nocapture to profile).
#[test]
#[ignore]
fn profile_gravity_pipeline() {
    profile_warp(crate::Mapping::Gravity);
}

/// Timing probe for the sinusoidal pipeline (run manually with --ignored
/// --nocapture to profile).
#[test]
#[ignore]
fn profile_sinusoidal_pipeline() {
    profile_warp(crate::Mapping::Sinusoidal);
}

fn profile_warp(mapping: crate::Mapping) {
    use std::time::Instant;
    let (w, h) = (5120, 1440);
    let cfg = Config {
        base: 128, passes: 2, probability: 0.96,
        subdivision_strategy: crate::SubdivisionStrategy::RadiusInv,
        fg: 0xFF2E3440, bg: 0xFF3B4252, debug_tiles: false,
        excluded: 1 << 9,
        mappings: MappingChain::single(MappingSpec::new(mapping)),
        ..Config::default()
    };
    eprintln!("[prof] mapping: {mapping:?}");
    // Construction = one full warp (LUT + periodic source + mips + warp).
    let t = Instant::now();
    let mut p = test_pattern(w, h, cfg);
    eprintln!("[prof] Pattern::new (incl. first warp): {:?}", t.elapsed());

    let lut = p.square_mut().warp.take().unwrap();
    let t = Instant::now();
    let periodic = p.periodic_source();
    eprintln!("[prof] periodic_source: {:?}", t.elapsed());
    let t = Instant::now();
    let mips = WarpMips::from_ss(&periodic, p.grid().0, p.grid().1);
    eprintln!("[prof] WarpMips::from_ss: {:?}", t.elapsed());
    let t = Instant::now();
    let mut warped = vec![0u32; w * h];
    warp_image(&mips, &lut, &mut warped, w, h);
    eprintln!("[prof] warp_image: {:?}", t.elapsed());
    let t = Instant::now();
    let _ = p.downsample_full();
    eprintln!("[prof] downsample_full: {:?}", t.elapsed());
    p.square_mut().warp = Some(lut);
}

/// The incremental torus source must equal a naive render of every tile
/// (with wrapped copies) over the whole grid. Mixing coordinate spaces
/// once left holes along the edge band.
#[test]
fn periodic_source_matches_a_naive_torus_render() {
    use crate::SubdivisionStrategy;
    for strategy in [SubdivisionStrategy::None, SubdivisionStrategy::SymmetricIn] {
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let (w, h) = (200, 130); // deliberately not a whole number of tiles
        let p = test_pattern(w, h, cfg);
        let incremental = p.periodic_source();

        let (gw, gh) = p.grid();
        let (cw, ch) = (gw * SS, gh * SS);
        let mut naive = vec![cfg.bg; cw * ch];
        let clip = Clip { x0: 0, y0: 0, x1: cw, y1: ch };
        let (wi, hi) = (gw as isize, gh as isize);
        for t in &p.square().tiles {
            let r = t.rect(cfg.base);
            let m = overflow_margin(r.w);
            let mut xs = vec![0isize];
            if r.x < m {
                xs.push(wi);
            }
            if r.x + r.w + m > gw {
                xs.push(-wi);
            }
            let mut ys = vec![0isize];
            if r.y < m {
                ys.push(hi);
            }
            if r.y + r.h + m > gh {
                ys.push(-hi);
            }
            for &ox in &xs {
                for &oy in &ys {
                    draw_tile_offset(
                        &mut naive, gw, gh, t.x, t.y, ox as f64, oy as f64,
                        t.size(cfg.base), t.depth & 1 == 1, t.rot as usize, t.mirror,
                        cfg.fg, cfg.bg, &p.square().polys[t.motif as usize], clip,
                    );
                }
            }
        }
        let diff = incremental.iter().zip(&naive).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "{strategy:?}: {diff} px differ from a naive torus render");
    }
}

#[test]
fn hyperbolic_warp_fills_the_screen() {
    use crate::Mapping;
    let cfg = Config::with_mapping(Mapping::Hyperbolic);
    let pattern = test_pattern(320, 240, cfg);
    let out = pattern.downsample_full();
    assert_eq!(out.len(), 320 * 240 * 4);
    // Every pixel is opaque: the disk covers the whole background.
    assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
    // Not a flat color (the pattern is actually visible).
    let colors: std::collections::HashSet<[u8; 3]> =
        out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
    assert!(colors.len() > 2);
}

#[test]
fn gravity_warp_fills_the_screen() {
    use crate::Mapping;
    let cfg = Config::with_mapping(Mapping::Gravity);
    let pattern = test_pattern(320, 240, cfg);
    let out = pattern.downsample_full();
    assert_eq!(out.len(), 320 * 240 * 4);
    // Every pixel is opaque: the well covers the whole background.
    assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
    // Not a flat color (the pattern is actually visible).
    let colors: std::collections::HashSet<[u8; 3]> =
        out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
    assert!(colors.len() > 2);
}

#[test]
fn sinusoidal_warp_fills_the_screen() {
    use crate::{Mapping, SubdivisionStrategy};
    for strategy in [SubdivisionStrategy::None, SubdivisionStrategy::SymmetricIn] {
        let cfg = Config {
            mappings: MappingChain::single(MappingSpec::new(Mapping::Sinusoidal)),
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let pattern = test_pattern(320, 240, cfg);
        let out = pattern.downsample_full();
        assert_eq!(out.len(), 320 * 240 * 4);
        // Every pixel is opaque.
        assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        // Not a flat color (the pattern is actually visible).
        let colors: std::collections::HashSet<[u8; 3]> =
            out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        assert!(colors.len() > 2);
    }
}

#[test]
fn sinusoidal_angle_warp_fills_the_screen() {
    use crate::Mapping;
    for angle in [0.0, 45.0, 90.0, 180.0, 270.0] {
        let cfg = Config {
            mappings: MappingChain::single(MappingSpec {
                mapping: Mapping::SinusoidalAngle,
                sinusoidal_angle: angle,
                ..MappingSpec::default()
            }),
            ..Config::default()
        };
        let pattern = test_pattern(320, 240, cfg);
        let out = pattern.downsample_full();
        assert_eq!(out.len(), 320 * 240 * 4);
        assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        let colors: std::collections::HashSet<[u8; 3]> =
            out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        assert!(colors.len() > 2, "angle {angle}: flat output");
    }
}

#[test]
fn perlin_warp_fills_the_screen() {
    use crate::{Mapping, SubdivisionStrategy};
    for strategy in [SubdivisionStrategy::None, SubdivisionStrategy::SymmetricIn] {
        let cfg = Config {
            mappings: MappingChain::single(MappingSpec::new(Mapping::PerlinDisplacement)),
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let pattern = test_pattern(320, 240, cfg);
        let out = pattern.downsample_full();
        assert_eq!(out.len(), 320 * 240 * 4);
        assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        let colors: std::collections::HashSet<[u8; 3]> =
            out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
        assert!(colors.len() > 2);
    }
}

#[test]
fn sinusoidal_warp_refreshes_after_animation() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec::new(Mapping::Sinusoidal)),
        base: 64,
        passes: 2,
        probability: 0.9,
        ..Config::default()
    };
    let (w, h) = (320, 240);
    let mut p = test_pattern(w, h, cfg);
    let before = p.downsample_full();
    std::thread::sleep(crate::warp::WARP_MIN_INTERVAL + std::time::Duration::from_millis(20));
    let rects = p.rotate(10);
    assert_eq!(rects.len(), 1, "a warp refresh damages the whole canvas");
    assert_eq!((rects[0].x, rects[0].y, rects[0].w, rects[0].h), (0, 0, w, h));
    let after = p.downsample_full();
    assert_ne!(before, after, "the warped image should change after tiles rotated");
}

#[test]
fn torus_rgba_matches_periodic_source_and_region_crops() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.8,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        ..Config::default()
    };
    let p = test_pattern(300, 200, cfg);
    let (gw, gh) = p.grid();
    assert!(gw >= 300 && gh >= 200);
    let full = p.torus_rgba();
    assert_eq!(full.len(), gw * SS * gh * SS * 4);

    let raw = p.periodic_source();
    let expect: Vec<u8> = raw
        .iter()
        .flat_map(|&c| [
            ((c >> 16) & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            (c & 0xFF) as u8,
            0xFF,
        ])
        .collect();
    assert_eq!(full, expect, "torus_rgba must match the periodic torus source");

    // A region is exactly the matching crop of the full image.
    let rect = crate::Rect {
        x: 20,
        y: 10,
        w: 70,
        h: 50,
    };
    let region = p.torus_rgba_rect(rect);
    assert_eq!(region.len(), rect.w * SS * rect.h * SS * 4);
    let stride = gw * SS * 4;
    for row in 0..rect.h * SS {
        let src = (rect.y * SS + row) * stride + rect.x * SS * 4;
        let dst = row * rect.w * SS * 4;
        assert_eq!(
            &region[dst..dst + rect.w * SS * 4],
            &full[src..src + rect.w * SS * 4],
            "region row {row} differs"
        );
    }
}

#[test]
fn torus_dirty_covers_every_changed_pixel() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.9,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    assert!(p.take_torus_dirty().is_empty(), "no changes before any op");
    let grid = p.grid();
    let stride = grid.0 * SS * 4;
    let check = |before: &[u8], after: &[u8], dirty: &[crate::Rect], label: &str| {
        assert!(!dirty.is_empty(), "{label}: expected dirty rects");
        let (gw, gh) = grid;
        let mut changed = 0;
        for y in 0..gh * SS {
            for x in 0..gw * SS {
                let i = y * stride + x * 4;
                if before[i..i + 4] != after[i..i + 4] {
                    changed += 1;
                    let inside = dirty.iter().any(|r| {
                        x >= r.x * SS
                            && x < (r.x + r.w) * SS
                            && y >= r.y * SS
                            && y < (r.y + r.h) * SS
                    });
                    assert!(inside, "{label}: changed pixel ({x},{y}) outside dirty rects");
                }
            }
        }
        assert!(changed > 0, "{label}: nothing changed");
    };

    let before = p.torus_rgba();
    p.rotate(5);
    let dirty = p.take_torus_dirty();
    check(&before, &p.torus_rgba(), &dirty, "rotate");
    assert!(p.take_torus_dirty().is_empty(), "take clears the list");

    let before = p.torus_rgba();
    p.mutate(5);
    let dirty = p.take_torus_dirty();
    check(&before, &p.torus_rgba(), &dirty, "mutate");

    let before = p.torus_rgba();
    p.resorb(5);
    let dirty = p.take_torus_dirty();
    check(&before, &p.torus_rgba(), &dirty, "resorb");
}

#[test]
fn gravity_profile_public_accessors() {
    use crate::warp::GravityProfile;
    let p = GravityProfile::new(500.0, 0.2, 3.0, 1.2, 300.0);
    assert_eq!(p.table().len(), GravityProfile::SAMPLES + 1);
    assert_eq!(p.table()[0], 0.0);
    assert!((p.throat_radius() - 60.0).abs() < 1e-9);
    assert!((p.swirl() - 1.2).abs() < 1e-9);
    assert!((p.step() - 500.0 / GravityProfile::SAMPLES as f64).abs() < 1e-12);
    for i in [1usize, 100, 2048, 4096] {
        let r = i as f64 * p.step();
        assert!((p.table()[i] - p.radial(r).0).abs() < 1e-9, "sample {i}");
    }
}

#[test]
fn refresh_warp_now_ignores_the_throttle() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec::new(Mapping::Hyperbolic)),
        base: 64,
        passes: 2,
        probability: 0.9,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    let before = p.downsample_full();
    // Immediately after construction, animation ticks are throttled.
    p.rotate(20);
    assert!(p.refresh_warp_now().is_some(), "forced refresh returns the dirty rect");
    assert_ne!(
        before,
        p.downsample_full(),
        "forced refresh should apply the rotations immediately"
    );
}

fn assert_mirrored(out: &[u8], w: usize, h: usize, label: &str) {
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let lr = (y * w + (w - 1 - x)) * 4;
            assert_eq!(
                out[i..i + 4],
                out[lr..lr + 4],
                "{label}: not left-right mirrored at ({x},{y})"
            );
            let ud = ((h - 1 - y) * w + x) * 4;
            assert_eq!(
                out[i..i + 4],
                out[ud..ud + 4],
                "{label}: not top-bottom mirrored at ({x},{y})"
            );
        }
    }
}

fn assert_tiles_mirrored(p: &Pattern) {
    let (gw, gh) = p.grid();
    let quarter: Vec<_> = p.square().tiles.iter().filter(|t| t.mirror == 0).collect();
    assert!(quarter.iter().all(|t| t.x < gw / 2 && t.y < gh / 2));
    for t in &quarter {
        let s = t.size(p.config().base);
        for (x, y, mirror) in [
            (t.x, t.y, 0),
            (t.x, gh - t.y - s, MIRROR_Y),
            (gw - t.x - s, t.y, MIRROR_X),
            (gw - t.x - s, gh - t.y - s, MIRROR_X | MIRROR_Y),
        ] {
            let found = p
                .square()
                .tiles
                .iter()
                .find(|tt| tt.x == x && tt.y == y)
                .expect("missing mirror tile");
            assert_eq!(found.mirror, mirror);
            assert_eq!(
                (found.depth, found.motif, found.rot),
                (t.depth, t.motif, t.rot)
            );
        }
    }
    assert_eq!(p.square().tiles.len(), quarter.len() * 4);
}

#[test]
fn symmetric_pattern_mirrors_the_top_left_quarter() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 3,
        probability: 0.9,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        ..Config::default()
    };
    let (w, h) = (600, 350);
    let p = test_pattern(w, h, cfg);
    // Even tile counts, grid centred on the screen.
    assert_eq!(p.grid(), (640, 384));
    assert_eq!(p.view(), (20, 17));
    assert_tiles_mirrored(&p);
}

/// Animations act on the top-left quarter and rebuild the mirror images,
/// so the pattern stays exactly symmetric when rotating, mutating and
/// resorbing.
#[test]
fn symmetric_animation_keeps_the_mirror() {
    use crate::SubdivisionStrategy;
    for strategy in [
        SubdivisionStrategy::SymmetricIn,
        SubdivisionStrategy::SymmetricOut,
    ] {
        let cfg = Config {
            base: 64,
            passes: 3,
            probability: 0.9,
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let (w, h) = (512, 256);
        let mut p = test_pattern(w, h, cfg);
        let before = p.downsample_full();
        for round in 0..5 {
            p.rotate(20);
            assert_tiles_mirrored(&p);
            p.mutate(20);
            assert_tiles_mirrored(&p);
            p.resorb(20);
            assert_tiles_mirrored(&p);
            let out = p.downsample_full();
            assert_mirrored(&out, w, h, &format!("{strategy:?} round {round}"));
        }
        assert_ne!(p.downsample_full(), before, "the animation changed nothing");
    }
}

#[test]
fn symmetric_render_is_mirrored() {
    use crate::SubdivisionStrategy;
    for strategy in [
        SubdivisionStrategy::SymmetricIn,
        SubdivisionStrategy::SymmetricOut,
    ] {
        // Whole tiles and deliberately non-tile-aligned screens.
        for (w, h) in [(512, 256), (600, 350)] {
            let cfg = Config {
                base: 64,
                passes: 3,
                probability: 0.9,
                subdivision_strategy: strategy,
                ..Config::default()
            };
            let pattern = test_pattern(w, h, cfg);
            let out = pattern.downsample_full();
            assert_mirrored(&out, w, h, &format!("{strategy:?} {w}x{h}"));
            let colors: std::collections::HashSet<[u8; 3]> =
                out.chunks_exact(4).map(|px| [px[0], px[1], px[2]]).collect();
            assert!(colors.len() > 2);
        }
    }
}

#[test]
fn symmetric_strategies_favour_centre_or_corner() {
    use crate::SubdivisionStrategy;
    let base = 128;
    let (w, h) = (1024, 768);
    let count = |strategy| {
        let cfg = Config {
            base,
            passes: 3,
            probability: 1.0,
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let p = Pattern::with_seed(w, h, cfg, crate::rng::stable_seed(w, h));
        let corner = p
            .square()
            .tiles
            .iter()
            .filter(|t| t.x < base && t.y < base)
            .count();
        let centre = p
            .square()
            .tiles
            .iter()
            .filter(|t| {
                t.x >= w / 2 - base
                    && t.x < w / 2 + base
                    && t.y >= h / 2 - base
                    && t.y < h / 2 + base
            })
            .count();
        (corner, centre)
    };
    let (corner_in, centre_in) = count(SubdivisionStrategy::SymmetricIn);
    assert!(
        centre_in > 4 * corner_in,
        "symmetric-in: corner {corner_in}, centre {centre_in}"
    );
    let (corner_out, centre_out) = count(SubdivisionStrategy::SymmetricOut);
    assert!(
        corner_out > centre_out,
        "symmetric-out: corner {corner_out}, centre {centre_out}"
    );
}

#[test]
fn symmetric_warps_fill_the_screen() {
    use crate::{Mapping, SubdivisionStrategy};
    for mapping in [Mapping::Hyperbolic, Mapping::Gravity] {
        for strategy in [
            SubdivisionStrategy::SymmetricIn,
            SubdivisionStrategy::SymmetricOut,
        ] {
            let cfg = Config {
                mappings: MappingChain::single(MappingSpec::new(mapping)),
                subdivision_strategy: strategy,
                ..Config::default()
            };
            let pattern = test_pattern(320, 240, cfg);
            let out = pattern.downsample_full();
            assert_eq!(out.len(), 320 * 240 * 4);
            assert!(out.chunks_exact(4).all(|px| px[3] == 0xFF));
        }
    }
}

fn is_red_shm(shm: &[u8], x: usize, y: usize, w: usize) -> bool {
    let o = (y * w + x) * 4;
    shm[o] == 0 && shm[o + 1] == 0 && shm[o + 2] == 0xFF && shm[o + 3] == 0xFF
}

#[test]
fn debug_tile_borders_are_drawn_for_rotated_tiles() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.0,
        subdivision_strategy: SubdivisionStrategy::None,
        debug_tiles: true,
        ..Config::default()
    };
    let (w, h) = (256, 192);
    let mut p = test_pattern(w, h, cfg);
    let before = p.downsample_full();
    assert!(
        before
            .chunks_exact(4)
            .all(|px| !(px[0] == 0 && px[1] == 0 && px[2] == 0xFF)),
        "no tile has rotated yet"
    );

    let _ = p.rotate(1);
    let out = p.downsample_full();
    let rotated: Vec<_> = p.square().tiles.iter().filter(|t| t.changed).collect();
    assert_eq!(rotated.len(), 1);
    let t = rotated[0];
    let s = t.size(cfg.base);
    for (x, y) in [
        (t.x, t.y),
        (t.x + s - 1, t.y),
        (t.x, t.y + s - 1),
        (t.x + s - 1, t.y + s - 1),
        (t.x + s / 2, t.y),
        (t.x + s / 2, t.y + s - 1),
        (t.x, t.y + s / 2),
        (t.x + s - 1, t.y + s / 2),
    ] {
        assert!(
            is_red_shm(&out, x, y, w),
            "border missing or overdrawn at ({x},{y})"
        );
    }
}

#[test]
fn debug_tile_borders_follow_the_mirror() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.0,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        debug_tiles: true,
        ..Config::default()
    };
    let (w, h) = (512, 256);
    let mut p = test_pattern(w, h, cfg);
    let _ = p.rotate(1);
    let out = p.downsample_full();
    let rotated: Vec<_> = p.square().tiles.iter().filter(|t| t.changed).collect();
    assert_eq!(rotated.len(), 4, "one tile per mirrored quarter");
    for t in &rotated {
        let s = t.size(cfg.base);
        for (x, y) in [
            (t.x, t.y),
            (t.x + s - 1, t.y),
            (t.x, t.y + s - 1),
            (t.x + s - 1, t.y + s - 1),
        ] {
            assert!(
                is_red_shm(&out, x, y, w),
                "mirrored border missing at ({x},{y})"
            );
        }
    }
}

#[test]
fn torus_source_includes_debug_tile_borders() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.0,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        debug_tiles: true,
        ..Config::default()
    };
    let (w, h) = (512, 256);
    let mut p = test_pattern(w, h, cfg);
    let before = p.torus_rgba();
    assert!(
        before
            .chunks_exact(4)
            .all(|px| !(px[0] == 0xFF && px[1] == 0 && px[2] == 0)),
        "no tile has rotated yet"
    );

    let _ = p.rotate(1);
    let img = p.torus_rgba();
    let (gw, _gh) = p.grid();
    let ss = crate::SUPERSAMPLE;
    let stride = gw * ss * 4;
    let rotated: Vec<_> = p.square().tiles.iter().filter(|t| t.changed).collect();
    assert_eq!(rotated.len(), 4);
    for t in &rotated {
        let s = t.size(cfg.base);
        for (dx, dy) in [(0, 0), (s - 1, 0), (0, s - 1), (s - 1, s - 1)] {
            let x = (t.x + dx) * ss;
            let y = (t.y + dy) * ss;
            let o = y * stride + x * 4;
            assert_eq!(
                &img[o..o + 4],
                &[255, 0, 0, 255],
                "red border missing in torus source at ({},{})",
                t.x + dx,
                t.y + dy
            );
        }
    }

    // A dirty-rect upload also includes the borders at the right offset.
    let t = rotated[0];
    let s = t.size(cfg.base);
    let m = crate::raster::overflow_margin(s);
    let rx = t.x.saturating_sub(m);
    let ry = t.y.saturating_sub(m);
    let rect = crate::Rect {
        x: rx,
        y: ry,
        w: (t.x + s + m).min(gw) - rx,
        h: (t.y + s + m).min(_gh) - ry,
    };
    let region = p.torus_rgba_rect(rect);
    let stride = rect.w * ss * 4;
    let o = (t.y - rect.y) * ss * stride + (t.x - rect.x) * ss * 4;
    assert_eq!(&region[o..o + 4], &[255, 0, 0, 255]);
    if !p.torus_rect_needs_wrap(rect) {
        assert_eq!(
            p.torus_rgba_from_buffer(rect),
            region,
            "buffer-uploaded region must include the debug border"
        );
    }
}

fn assert_debug_border(out: &[u8], x: usize, y: usize, size: usize, screen_w: usize) {
    for (px, py) in [
        (x, y),
        (x + size - 1, y),
        (x, y + size - 1),
        (x + size - 1, y + size - 1),
        (x + size / 2, y),
        (x + size / 2, y + size - 1),
        (x, y + size / 2),
        (x + size - 1, y + size / 2),
    ] {
        assert!(
            is_red_shm(out, px, py, screen_w),
            "debug border missing or overdrawn at ({px},{py})"
        );
    }
}

#[test]
fn debug_tile_borders_are_drawn_for_mutation() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.0,
        subdivision_strategy: SubdivisionStrategy::None,
        debug_tiles: true,
        ..Config::default()
    };
    let (w, h) = (256, 192);
    let mut p = test_pattern(w, h, cfg);
    let _ = p.mutate(1);
    let out = p.downsample_full();
    let mutated: Vec<_> = p.square().tiles.iter().filter(|t| t.changed).collect();
    assert_eq!(mutated.len(), 1, "one mutated tile");
    let t = mutated[0];
    assert_debug_border(&out, t.x, t.y, t.size(cfg.base), w);
}

#[test]
fn debug_tile_borders_are_drawn_for_resorption() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.5,
        subdivision_strategy: SubdivisionStrategy::None,
        debug_tiles: true,
        ..Config::default()
    };
    let (w, h) = (512, 384);
    let mut p = test_pattern(w, h, cfg);
    assert!(p.square().tiles.iter().all(|t| !t.changed));
    let _ = p.resorb(200);
    let out = p.downsample_full();
    let changed: Vec<_> = p.square().tiles.iter().filter(|t| t.changed).collect();
    assert!(
        !changed.is_empty(),
        "resorption should have changed some tiles"
    );
    for t in changed.iter().take(40) {
        assert_debug_border(&out, t.x, t.y, t.size(cfg.base), w);
    }
}

#[test]
fn pattern_sinusoidal_phase_updates_the_cpu_render() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Sinusoidal,
            sinusoidal_amplitude: 0.25,
            sinusoidal_scale: 1.0,
            sinusoidal_cycle: 1.0,
            ..MappingSpec::default()
        }),
        base: 128,
        passes: 2,
        probability: 0.8,
        ..Config::default()
    };
    for mapping in [Mapping::Sinusoidal, Mapping::SinusoidalAngle] {
        let mut p = test_pattern(
            320,
            240,
            Config {
                mappings: MappingChain::single(MappingSpec {
                    mapping,
                    sinusoidal_amplitude: 0.25,
                    sinusoidal_scale: 1.0,
                    sinusoidal_cycle: 1.0,
                    ..MappingSpec::default()
                }),
                ..cfg
            },
        );
        let start = p.downsample_full();
        // 0.25 s at 1 cycle/s = π/2 phase.
        p.set_animation_time(0.25);
        assert_ne!(
            start,
            p.downsample_full(),
            "{mapping:?}: animation time must change the image"
        );
        // 1.0 s at 1 cycle/s = 2π, equal to phase 0.
        p.set_animation_time(1.0);
        assert_eq!(
            start,
            p.downsample_full(),
            "{mapping:?}: 2π phase equals 0"
        );
    }
}

#[test]
fn pattern_new_is_time_seeded_and_with_seed_is_reproducible() {
    use crate::rng::{stable_seed, Rng};
    // Rng::new mixes time entropy; two calls with the same base seed differ.
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    assert_ne!(a.next_u64(), b.next_u64());
    // Rng::from_seed is deterministic.
    let mut a = Rng::from_seed(42);
    let mut b = Rng::from_seed(42);
    assert_eq!(a.next_u64(), b.next_u64());

    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.5,
        excluded: 0,
        ..Config::default()
    };
    // Pattern::new differs per call even for the same size/config.
    let p1 = Pattern::new(256, 192, cfg);
    let p2 = Pattern::new(256, 192, cfg);
    assert_ne!(p1.downsample_full(), p2.downsample_full());

    // Pattern::with_seed is reproducible; stable_seed is the old fixed formula.
    let seed = stable_seed(256, 192);
    assert_eq!(seed, 0x0A24_BEEF_CAFE_F00D ^ ((256u64) << 32) ^ 192u64);
    let p1 = Pattern::with_seed(256, 192, cfg, seed);
    let p2 = Pattern::with_seed(256, 192, cfg, seed);
    assert_eq!(p1.downsample_full(), p2.downsample_full());
    let p3 = Pattern::with_seed(256, 192, cfg, seed ^ 1);
    assert_ne!(p1.downsample_full(), p3.downsample_full());
}

#[test]
fn torus_buffer_region_matches_tile_render_away_from_seams() {
    use crate::{Rect, SubdivisionStrategy};
    for strategy in [
        SubdivisionStrategy::None,
        SubdivisionStrategy::SymmetricIn,
        SubdivisionStrategy::SymmetricOut,
    ] {
        let cfg = Config {
            base: 64,
            passes: 2,
            probability: 0.8,
            subdivision_strategy: strategy,
            ..Config::default()
        };
        let mut p = test_pattern(320, 240, cfg);
        let _ = p.rotate(5);
        let _ = p.mutate(3);
        let _ = p.resorb(3);
        let (gw, gh) = p.grid();
        let margin = crate::raster::overflow_margin(cfg.base) + 4;
        let rect = Rect {
            x: margin,
            y: margin,
            w: (gw - 2 * margin).min(96),
            h: (gh - 2 * margin).min(96),
        };
        assert!(rect.w > 0 && rect.h > 0);
        assert!(!p.torus_rect_needs_wrap(rect));
        assert_eq!(
            p.torus_rgba_from_buffer(rect),
            p.torus_rgba_rect(rect),
            "{strategy:?}: buffer copy differs from tile render"
        );
        // A rect on the torus seam is flagged for wrapped rendering.
        let seam = Rect {
            x: 0,
            y: 0,
            w: 16,
            h: 16,
        };
        assert!(p.torus_rect_needs_wrap(seam));
        let ss = crate::SUPERSAMPLE;
        assert_eq!(p.torus_rgba_rect(seam).len(), 16 * ss * 16 * ss * 4);
    }
}

#[test]
fn torus_bgra_matches_rgba_with_swapped_channels() {
    let cfg = Config {
        base: 64,
        passes: 1,
        probability: 0.8,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    let _ = p.rotate(3);
    let rgba = p.torus_rgba();
    let bgra = p.torus_bgra();
    assert_eq!(rgba.len(), bgra.len());
    for (r, b) in rgba.chunks_exact(4).zip(bgra.chunks_exact(4)) {
        assert_eq!(b[0], r[2]);
        assert_eq!(b[1], r[1]);
        assert_eq!(b[2], r[0]);
        assert_eq!(b[3], 0xFF);
    }
    let (gw, gh) = p.grid();
    let ss = crate::SUPERSAMPLE;
    assert_eq!(p.torus_buffer_stride(), gw * ss * 4);
    assert_eq!(p.torus_buffer_bgra().len(), gw * ss * gh * ss * 4);

    let margin = crate::raster::overflow_margin(cfg.base) + 4;
    let rect = crate::Rect {
        x: margin,
        y: margin,
        w: 48,
        h: 48,
    };
    assert!(!p.torus_rect_needs_wrap(rect));
    let rgba_rect = p.torus_rgba_rect(rect);
    let bgra_rect = p.torus_bgra_rect(rect);
    for (r, b) in rgba_rect.chunks_exact(4).zip(bgra_rect.chunks_exact(4)) {
        assert_eq!([b[0], b[1], b[2], b[3]], [r[2], r[1], r[0], 0xFF]);
    }
}

#[test]
fn changed_tile_rects_track_animation_and_mirrors() {
    use crate::{Rect, SubdivisionStrategy};
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.0,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        ..Config::default()
    };
    let mut p = test_pattern(512, 256, cfg);
    assert!(p.changed_tile_rects().is_empty());

    let _ = p.rotate(1);
    let rects = p.changed_tile_rects();
    assert_eq!(rects.len(), 4, "one per mirrored quarter");
    let (gw, gh) = p.grid();
    assert!(rects
        .iter()
        .all(|r| r.x + r.w <= gw && r.y + r.h <= gh && r.w == 64 && r.h == 64));
    let hit = Rect {
        x: rects[0].x,
        y: rects[0].y,
        w: 1,
        h: 1,
    };
    let filtered = p.changed_tile_rects_in(&[hit]);
    assert!(
        filtered
            .iter()
            .any(|r| r.x == rects[0].x && r.y == rects[0].y),
        "filtered rects must include an intersecting changed tile"
    );
    let miss = Rect {
        x: gw - 1,
        y: gh - 1,
        w: 1,
        h: 1,
    };
    if !rects
        .iter()
        .any(|r| r.x < miss.x + 1 && r.x + r.w > miss.x && r.y < miss.y + 1 && r.y + r.h > miss.y)
    {
        assert!(p.changed_tile_rects_in(&[miss]).is_empty());
    }

    // Mutation marks its mirrored copies too.
    let mut p = test_pattern(512, 256, cfg);
    let _ = p.mutate(1);
    assert_eq!(p.changed_tile_rects().len(), 4);
}

#[test]
fn gpu_source_pattern_skips_the_cpu_buffer_but_keeps_tile_state() {
    use crate::SubdivisionStrategy;
    let cfg = Config {
        base: 64,
        passes: 2,
        probability: 0.8,
        subdivision_strategy: SubdivisionStrategy::SymmetricIn,
        ..Config::default()
    };
    let mut p = Pattern::new_gpu_source(320, 240, cfg);
    let before = p.tile_instances();
    assert!(!before.is_empty());
    // Mirrored copies are present (all four quadrants).
    assert!(before.iter().any(|t| t.mirror == 0));
    assert!(before.iter().any(|t| t.mirror != 0));
    // No CPU supersampled buffer is allocated for GPU-source patterns.
    assert!(p.torus_buffer_bgra().is_empty());
    let _ = p.rotate(5);
    assert!(p.has_pending_tile_changes(), "tile change must be signalled");
    assert!(!p.take_torus_dirty().is_empty());
    assert!(!p.has_pending_tile_changes());
    assert!(p.torus_buffer_bgra().is_empty());
    let after = p.tile_instances();
    assert_ne!(before, after);
}

#[test]
fn pattern_spin_updates_the_cpu_render() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Spin,
            spin_rate: 0.25,
            ..MappingSpec::default()
        }),
        base: 128,
        passes: 2,
        probability: 0.8,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    let start = p.downsample_full();
    p.set_animation_time(0.25);
    assert_ne!(start, p.downsample_full(), "animation time must change the image");
    p.set_animation_time(0.0);
    assert_eq!(start, p.downsample_full(), "returning to time 0 restores the image");
}

#[test]
fn pattern_perlin_rate_updates_the_cpu_render() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::PerlinDisplacement,
            perlin_rate: 0.5,
            ..MappingSpec::default()
        }),
        base: 128,
        passes: 2,
        probability: 0.8,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    let start = p.downsample_full();
    p.set_animation_time(0.5);
    assert_ne!(start, p.downsample_full(), "perlin rate time must change the image");
    p.set_animation_time(0.0);
    assert_eq!(start, p.downsample_full(), "returning to time 0 restores the image");
}

#[test]
fn pattern_zoom_rate_updates_the_cpu_render() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Zoom,
            zoom_amplitude: 2.0,
            zoom_rate: 1.0,
            ..MappingSpec::default()
        }),
        base: 128,
        passes: 2,
        probability: 0.8,
        ..Config::default()
    };
    let mut p = test_pattern(320, 240, cfg);
    let start = p.downsample_full();
    // t = 0.5 s at 1 Hz reaches amplitude 2.0.
    p.set_animation_time(0.5);
    assert_ne!(start, p.downsample_full(), "zoom animation must change the image");
    // t = 1.0 s returns to factor 1.0.
    p.set_animation_time(1.0);
    assert_eq!(start, p.downsample_full(), "full oscillation returns to 1.0");
}
