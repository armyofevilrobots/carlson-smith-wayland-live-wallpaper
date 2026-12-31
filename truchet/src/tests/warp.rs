use crate::config::{Config, MappingChain, MappingSpec};
use crate::warp::{warp_image, GravityProfile, SinusoidalProfile, WarpLut, WarpMips};

#[test]
fn gravity_profile_is_monotone_and_matches_the_surface_slope() {
    // Radius 500, throat 0.2*300 = 60, depth 3, swirl 1.2.
    let p = GravityProfile::new(500.0, 0.2, 3.0, 1.2, 300.0);
    assert_eq!(p.radial(0.0).0, 0.0);
    let mut prev = 0.0;
    for i in 1..=100 {
        let r = i as f64 * 5.0;
        let (rho, drho) = p.radial(r);
        assert!(rho > prev, "rho must increase at r={r}");
        prev = rho;
        // The analytic slope of the well surface at this radius.
        let d = r * r + p.rt * p.rt;
        let expect = (1.0 + (p.c / d) * (p.c / d)).sqrt();
        assert!((drho - expect).abs() < 1e-9, "r={r}: slope {drho} vs {expect}");
        if r >= 5.0 {
            let (before, _) = p.radial(r - 5.0);
            let numeric = (rho - before) / 5.0;
            // A chord slope equals the point slope at some midpoint; the
            // surface slope is monotone, so compare at r - 2.5.
            let mid = r - 2.5;
            let d = mid * mid + p.rt * p.rt;
            let expect_mid = (1.0 + (p.c / d) * (p.c / d)).sqrt();
            assert!(
                (numeric - expect_mid).abs() < 0.01,
                "r={r}: numeric slope {numeric} vs {expect_mid}"
            );
        }
    }
    // Far from the well the surface is flat: the slope returns to 1.
    assert!((p.radial(500.0).1 - 1.0).abs() < 0.01);
}

#[test]
fn gravity_swirl_decays_from_the_centre() {
    let p = GravityProfile::new(500.0, 0.2, 3.0, 1.2, 300.0);
    assert!((p.angular(0.0).0 - 1.2).abs() < 1e-12);
    let mut prev = p.angular(0.0).0;
    for i in 1..=50 {
        let omega = p.angular(i as f64 * 10.0).0;
        assert!(omega < prev && omega > 0.0, "swirl must decay monotonically");
        prev = omega;
    }
    // The analytic derivative matches a central difference.
    let (_, domega) = p.angular(60.0);
    let h = 1e-6;
    let numeric = (p.angular(60.0 + h).0 - p.angular(60.0 - h).0) / (2.0 * h);
    assert!((domega - numeric).abs() < 1e-6);
}

#[test]
fn gravity_lut_is_continuous_and_minifies_at_the_well() {
    use crate::Mapping;
    let cfg = Config::with_mapping(Mapping::Gravity);
    let lut = WarpLut::new(800, 600, (800, 600), cfg);
    // The map is smooth and unwrapped, so neighbouring LUT nodes differ by
    // at most a few source pixels per 8px step (a tear or fold would jump).
    for j in 0..lut.rows {
        for i in 0..lut.cols {
            let at = j * lut.cols + i;
            assert!(lut.sx[at].is_finite() && lut.sy[at].is_finite());
            assert!(lut.level[at] >= 0.0 && lut.level[at].is_finite());
            if i + 1 < lut.cols {
                let dx = (lut.sx[at + 1] - lut.sx[at]).abs();
                let dy = (lut.sy[at + 1] - lut.sy[at]).abs();
                assert!(dx < 8.0 * 32.0 && dy < 8.0 * 32.0, "jump at {i},{j}: {dx},{dy}");
            }
        }
    }
    // The well centre is strongly minified (the funnel packs pattern in);
    // the far corner is far less so (the arc-length map gently shrinks the
    // whole plane outward of the throat).
    let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
    assert!(lut.level[center] > 1.0, "centre should be minified, got {}", lut.level[center]);
    assert!(lut.level[0] < 1.0, "corner should be nearly 1:1, got {}", lut.level[0]);
}

#[test]
fn gravity_parameters_change_the_warp() {
    use crate::{Config, Mapping};
    let spec = MappingSpec::new(Mapping::Gravity);
    let base = Config {
        mappings: MappingChain::single(spec),
        ..Config::default()
    };
    let a = WarpLut::new(320, 240, (320, 240), base);
    let deeper = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                gravity_depth: spec.gravity_depth + 4.0,
                ..spec
            }),
            ..base
        },
    );
    let swirled = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                gravity_swirl: spec.gravity_swirl - 1.0,
                ..spec
            }),
            ..base
        },
    );
    // A node a few LUT steps out from the centre, where the well bites.
    let at = (a.rows / 2 + 2) * a.cols + a.cols / 2 + 3;
    assert!(
        (deeper.sx[at] - a.sx[at]).abs() > 0.5 || (deeper.sy[at] - a.sy[at]).abs() > 0.5,
        "depth did not change the warp"
    );
    assert!(
        (swirled.sx[at] - a.sx[at]).abs() > 0.5 || (swirled.sy[at] - a.sy[at]).abs() > 0.5,
        "swirl did not change the warp"
    );
}

#[test]
fn sinusoidal_factor_and_source_follow_the_formula() {
    // Example: 250px tiles, amplitude 0.25 (the maximum), scale k = 1.0.
    let amp = 0.25;
    let p = SinusoidalProfile::new(amp, 1.0, 250);
    assert!((p.factor_at(0.0) - 1.0).abs() < 1e-12);
    // With the screen centre on a tile boundary, the second tile's centre is
    // 1.5 tiles out and the outside edge of the third is 3 tiles out.
    assert!((p.factor_at(1.5 * 250.0) - 1.2494).abs() < 1e-3);
    assert!((p.factor_at(3.0 * 250.0) - 1.0353).abs() < 1e-3);
    for r in [0.0f64, 37.0, 125.0, 250.0, 375.0, 500.0, 750.0, 1000.0, 2500.0] {
        let expect = 1.0 + amp * ((r / 250.0) * 1.0).sin();
        assert!((p.factor_at(r) - expect).abs() < 1e-12, "r={r}");
    }

    // Negative amplitude swaps the magnified and compressed rings.
    let neg = SinusoidalProfile::new(-amp, 1.0, 250);
    assert!((neg.factor_at(125.0) - (1.0 - amp * 0.5_f64.sin())).abs() < 1e-12);

    // Source coordinates: the screen centre maps to the torus centre, and
    // offsets from it are scaled by f(r).
    let period = (1000usize, 800usize);
    let (cx, cy) = (500.0, 400.0);
    let (sx, sy, level) = p.source(cx, cy, cx, cy, period);
    assert!((sx - 500.0).abs() < 1e-9 && (sy - 400.0).abs() < 1e-9);
    assert_eq!(level, 0.0);

    let (sx, sy, _) = p.source(cx + 375.0, cy, cx, cy, period);
    let f = p.factor_at(375.0);
    assert!((sx - (500.0 + 375.0 * f)).abs() < 1e-9);
    assert!((sy - 400.0).abs() < 1e-9);

    let (sx, sy, _) = p.source(cx, cy - 250.0, cx, cy, period);
    let f = p.factor_at(250.0);
    assert!((sx - 500.0).abs() < 1e-9);
    assert!((sy - (400.0 - 250.0 * f)).abs() < 1e-9);

    // Diagonal point: both offsets scale by the same radial factor.
    let (px, py) = (cx + 300.0, cy - 400.0);
    let (sx, sy, _) = p.source(px, py, cx, cy, period);
    let f = p.factor_at(500.0);
    assert!((sx - (500.0 + 300.0 * f)).abs() < 1e-9);
    assert!((sy - (400.0 - 400.0 * f)).abs() < 1e-9);

    // Amplitude 0 is the identity mapping.
    let identity = SinusoidalProfile::new(0.0, 1.0, 250);
    let (sx, sy, level) = identity.source(cx + 123.0, cy - 45.0, cx, cy, period);
    assert!((sx - (cx + 123.0)).abs() < 1e-9);
    assert!((sy - (cy - 45.0)).abs() < 1e-9);
    assert_eq!(level, 0.0);
}

#[test]
fn sinusoidal_mip_level_matches_the_jacobian() {
    let p = SinusoidalProfile::new(0.25, 1.0, 250);
    let amp = p.amplitude;
    let period = (1000, 800);
    let (cx, cy) = (500.0, 400.0);
    for r in [0.0, 10.0, 125.0, 250.0, 375.0, 500.0, 750.0, 1000.0] {
        let (_, _, level) = p.source(cx + r, cy, cx, cy, period);
        let f = 1.0 + amp * (r / 250.0).sin();
        let df = amp * (r / 250.0).cos() / 250.0;
        let radial = f + r * df;
        let expect = f.abs().max(radial.abs()).max(1.0).log2() as f32;
        assert!((level - expect).abs() < 1e-5, "r={r}: {level} vs {expect}");
    }
    // In the compressed band the mip level is positive.
    let (_, _, level) = p.source(cx + 375.0, cy, cx, cy, period);
    assert!(level > 0.3, "expected minification in the compressed band, got {level}");
}

#[test]
fn sinusoidal_lut_is_continuous_and_minifies_in_bands() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Sinusoidal,
            sinusoidal_amplitude: 0.25,
            sinusoidal_scale: 1.0,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let lut = WarpLut::new(800, 600, (800, 600), cfg);
    for j in 0..lut.rows {
        for i in 0..lut.cols {
            let at = j * lut.cols + i;
            assert!(lut.sx[at].is_finite() && lut.sy[at].is_finite());
            assert!(lut.level[at] >= 0.0 && lut.level[at].is_finite());
            if i + 1 < lut.cols {
                let dx = (lut.sx[at + 1] - lut.sx[at]).abs();
                let dy = (lut.sy[at + 1] - lut.sy[at]).abs();
                assert!(dx < 8.0 * 4.0 && dy < 8.0 * 4.0, "jump at {i},{j}: {dx},{dy}");
            }
        }
    }
    // Centre is 1:1; a node ~1 tile out (base 180) is minified.
    let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
    assert!(lut.level[center] < 0.05, "centre should be 1:1, got {}", lut.level[center]);
    let at = (lut.rows / 2) * lut.cols + (lut.cols / 2 + 24);
    assert!(lut.level[at] > 0.4, "expected minification at node, got {}", lut.level[at]);
}

#[test]
fn sinusoidal_parameters_change_the_warp() {
    use crate::{Config, Mapping};
    let spec = MappingSpec::new(Mapping::Sinusoidal);
    let base = Config {
        mappings: MappingChain::single(spec),
        ..Config::default()
    };
    let a = WarpLut::new(320, 240, (320, 240), base);
    let stronger = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                sinusoidal_amplitude: 0.1,
                ..spec
            }),
            ..base
        },
    );
    let faster = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                sinusoidal_scale: 2.0,
                ..spec
            }),
            ..base
        },
    );
    // A node a few LUT steps from the centre, where the ripple bites.
    let at = (a.rows / 2 + 2) * a.cols + a.cols / 2 + 3;
    assert!(
        (stronger.sx[at] - a.sx[at]).abs() > 0.5 || (stronger.sy[at] - a.sy[at]).abs() > 0.5,
        "amplitude did not change the warp"
    );
    assert!(
        (faster.sx[at] - a.sx[at]).abs() > 0.5 || (faster.sy[at] - a.sy[at]).abs() > 0.5,
        "scale did not change the warp"
    );
}

#[test]
fn sinusoidal_angle_uses_the_projected_distance() {
    let period = (1000usize, 800usize);
    let (cx, cy) = (500.0, 400.0);
    let amp = 0.25;
    let f = 1.0 + amp * (375.0_f64 / 250.0).sin();
    assert!((f - 1.2494).abs() < 1e-3);

    // Angle 0: distance is |dx|; y has no effect on the factor.
    let p0 = SinusoidalProfile::with_angle(amp, 1.0, 250, 0.0);
    let (sx, sy, _) = p0.source(cx + 375.0, cy + 200.0, cx, cy, period);
    assert!((sx - (500.0 + 375.0 * f)).abs() < 1e-9);
    assert!((sy - (400.0 + 200.0 * f)).abs() < 1e-9);
    // Opposite side uses the same (unsigned) distance.
    let (sx, sy, _) = p0.source(cx - 375.0, cy + 200.0, cx, cy, period);
    assert!((sx - (500.0 - 375.0 * f)).abs() < 1e-9);
    assert!((sy - (400.0 + 200.0 * f)).abs() < 1e-9);
    // On the perpendicular axis the factor is 1.
    let (sx, sy, _) = p0.source(cx, cy + 300.0, cx, cy, period);
    assert!((sx - 500.0).abs() < 1e-9);
    assert!((sy - 700.0).abs() < 1e-9);

    // Angle 90: distance is |dy|; x has no effect on the factor.
    let p90 = SinusoidalProfile::with_angle(amp, 1.0, 250, 90.0);
    let (sx, sy, _) = p90.source(cx + 200.0, cy + 375.0, cx, cy, period);
    assert!((sx - (500.0 + 200.0 * f)).abs() < 1e-9);
    assert!((sy - (400.0 + 375.0 * f)).abs() < 1e-9);
    let (sx, sy, _) = p90.source(cx + 300.0, cy, cx, cy, period);
    assert!((sx - 800.0).abs() < 1e-9);
    assert!((sy - 400.0).abs() < 1e-9);

    // 45 degrees: distance is |(dx + dy) / sqrt(2)|.
    let p45 = SinusoidalProfile::with_angle(amp, 1.0, 250, 45.0);
    let (dx, dy) = (300.0, 300.0);
    let d = (dx + dy) / 2.0_f64.sqrt();
    let f45 = 1.0 + amp * (d / 250.0).sin();
    let (sx, sy, _) = p45.source(cx + dx, cy + dy, cx, cy, period);
    assert!((sx - (500.0 + dx * f45)).abs() < 1e-9);
    assert!((sy - (400.0 + dy * f45)).abs() < 1e-9);
    // Perpendicular to the 45 degree axis: projection 0 -> factor 1.
    let (sx, sy, _) = p45.source(cx + 300.0, cy - 300.0, cx, cy, period);
    assert!((sx - 800.0).abs() < 1e-9);
    assert!((sy - 100.0).abs() < 1e-9);
}

#[test]
fn sinusoidal_angle_mip_level_matches_the_jacobian() {
    let p = SinusoidalProfile::with_angle(0.25, 1.0, 250, 30.0);
    let amp = p.amplitude;
    let period = (1000, 800);
    let (cx, cy) = (500.0, 400.0);
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    for (dx, dy) in [
        (120.0f64, 0.0f64),
        (0.0, 200.0),
        (300.0, 200.0),
        (-150.0, 350.0),
        (600.0, -250.0),
    ] {
        let (_, _, level) = p.source(cx + dx, cy + dy, cx, cy, period);
        let u = dx * cos + dy * sin;
        let d = u.abs();
        let sign = if u < 0.0 { -1.0 } else { 1.0 };
        let (gx, gy) = (sign * cos, sign * sin);
        let f = 1.0 + amp * (d / 250.0).sin();
        let df = amp * (d / 250.0).cos() / 250.0;
        let a = f + df * dx * gx;
        let b = df * dx * gy;
        let c = df * dy * gx;
        let e = f + df * dy * gy;
        let trace = a * a + b * b + c * c + e * e;
        let det = a * e - b * c;
        let disc = (trace * trace - 4.0 * det * det).max(0.0);
        let lambda = 0.5 * (trace + disc.sqrt());
        let expect = lambda.max(1.0).sqrt().log2() as f32;
        assert!((level - expect).abs() < 1e-5, "({dx},{dy}): {level} vs {expect}");
    }
    // At the centre all offsets are zero, so the Jacobian is the identity.
    let (_, _, level) = p.source(cx, cy, cx, cy, period);
    assert_eq!(level, 0.0);
}

#[test]
fn sinusoidal_angle_lut_is_continuous_and_parameters_change_the_warp() {
    use crate::Mapping;
    let spec = MappingSpec {
        mapping: Mapping::SinusoidalAngle,
        sinusoidal_amplitude: 0.25,
        sinusoidal_scale: 1.0,
        sinusoidal_angle: 0.0,
        ..MappingSpec::default()
    };
    let base = Config {
        mappings: MappingChain::single(spec),
        ..Config::default()
    };
    let a = WarpLut::new(320, 240, (320, 240), base);
    for j in 0..a.rows {
        for i in 0..a.cols {
            let at = j * a.cols + i;
            assert!(a.sx[at].is_finite() && a.sy[at].is_finite());
            assert!(a.level[at] >= 0.0 && a.level[at].is_finite());
            if i + 1 < a.cols {
                let dx = (a.sx[at + 1] - a.sx[at]).abs();
                let dy = (a.sy[at + 1] - a.sy[at]).abs();
                assert!(dx < 8.0 * 4.0 && dy < 8.0 * 4.0, "jump at {i},{j}: {dx},{dy}");
            }
        }
    }
    // Changing the angle changes the warp.
    let rotated = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                sinusoidal_angle: 90.0,
                ..spec
            }),
            ..base
        },
    );
    let at = (a.rows / 2 + 5) * a.cols + a.cols / 2 + 8;
    assert!(
        (rotated.sx[at] - a.sx[at]).abs() > 0.5 || (rotated.sy[at] - a.sy[at]).abs() > 0.5,
        "angle did not change the warp"
    );
    // The centre stays 1:1 for every angle.
    let center = (a.rows / 2) * a.cols + a.cols / 2;
    assert!(a.level[center] < 0.05, "centre should be 1:1, got {}", a.level[center]);
}

#[test]
fn warp_preserves_colors() {
    // A uniform, asymmetric color must come out unchanged: any channel
    // swap (R<->B) would turn 0x804020 into 0x204080.
    let (w, h) = (64, 64);
    let color = 0xFF80_4020u32;
    let src = vec![color; w * h * 4]; // supersampled source
    let cfg = crate::Config::with_mapping(crate::Mapping::Hyperbolic);
    let lut = WarpLut::new(w, h, (w, h), cfg);
    let mut out = vec![0u32; w * h];
    warp_image(&WarpMips::from_ss(&src, w, h), &lut, &mut out, w, h);
    assert!(out.iter().all(|&c| c == color), "color changed under the warp");
}

#[test]
fn warp_is_sharp_at_the_centre_and_minified_at_the_edges() {
    // Wide canvas: the disk circumscribes the screen, so the left/right
    // edge midpoints approach the ideal points and compress strongly.
    let cfg = crate::Config::with_mapping(crate::Mapping::Hyperbolic);
    let lut = WarpLut::new(1000, 300, (1000, 300), cfg);
    let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
    assert!(lut.level[center] < 0.2, "centre should be ~1:1, got {}", lut.level[center]);
    let left_mid = (lut.rows / 2) * lut.cols;
    assert!(
        lut.level[left_mid] > 2.0,
        "edge should be minified, got {}",
        lut.level[left_mid]
    );
}

#[test]
fn sinusoidal_amplitude_is_limited_to_quarter() {
    use crate::config::{MAX_SINUSOIDAL_AMPLITUDE, MIN_SINUSOIDAL_AMPLITUDE};
    assert_eq!(MIN_SINUSOIDAL_AMPLITUDE, -0.25);
    assert_eq!(MAX_SINUSOIDAL_AMPLITUDE, 0.25);
    assert_eq!(SinusoidalProfile::new(0.9, 1.0, 250).amplitude, 0.25);
    assert_eq!(SinusoidalProfile::new(-0.9, 1.0, 250).amplitude, -0.25);
    assert_eq!(
        SinusoidalProfile::with_angle(0.5, 1.0, 250, 30.0).amplitude,
        0.25
    );
    assert_eq!(SinusoidalProfile::new(0.1, 1.0, 250).amplitude, 0.1);
}

#[test]
fn perlin_fields_have_distinct_seeds_and_share_parameters() {
    use crate::warp::{perlin_tables, PerlinProfile, PERLIN_SEED_X, PERLIN_SEED_Y};
    assert_ne!(PERLIN_SEED_X, PERLIN_SEED_Y);
    let (tx, ty) = perlin_tables();
    assert_eq!(tx.len(), 512);
    assert_eq!(ty.len(), 512);
    assert_ne!(
        tx, ty,
        "x and y displacement fields must use different permutations"
    );
    // Both fields are permutation tables: every value 0..=255 appears twice.
    let mut hist = [0usize; 256];
    for &v in tx.iter() {
        hist[v as usize] += 1;
    }
    assert!(hist.iter().all(|&c| c == 2));

    let p = PerlinProfile::new(4, 0.5, 1.0, 180);
    let (px, py) = p.tables();
    assert_eq!(px, &tx);
    assert_eq!(py, &ty);
    let (cx, cy) = (960.0, 540.0);
    let (dx, dy) = p.displacement(cx + 137.0, cy - 61.0, cx, cy);
    assert!(dx.abs() > 1e-6 && dy.abs() > 1e-6);
    assert_ne!(dx, dy, "x and y fields must be independent");
    // Deterministic across identically constructed profiles.
    let p2 = PerlinProfile::new(4, 0.5, 1.0, 180);
    assert_eq!((dx, dy), p2.displacement(cx + 137.0, cy - 61.0, cx, cy));
    // Zero amplitude is the identity displacement.
    let zero = PerlinProfile::new(4, 0.0, 1.0, 180);
    assert_eq!(zero.displacement(cx + 137.0, cy - 61.0, cx, cy), (0.0, 0.0));
    // The two fields use the same parameter set, only different seeds.
    let changed = PerlinProfile::new(4, 0.2, 1.0, 180);
    assert_eq!(changed.octaves, p.octaves);
    assert_eq!(changed.scale, p.scale);
    assert_eq!(changed.base, p.base);

    // Clamping of the configurable ranges.
    let lo = PerlinProfile::new(0, -9.0, 0.0, 0);
    assert_eq!(lo.octaves, crate::config::MIN_PERLIN_OCTAVES);
    assert_eq!(lo.amplitude, crate::config::MIN_PERLIN_AMPLITUDE);
    assert_eq!(lo.scale, crate::config::MIN_PERLIN_SCALE);
    let hi = PerlinProfile::new(99, 9.0, 99.0, 180);
    assert_eq!(hi.octaves, crate::config::MAX_PERLIN_OCTAVES);
    assert_eq!(hi.amplitude, crate::config::MAX_PERLIN_AMPLITUDE);
    assert_eq!(hi.scale, crate::config::MAX_PERLIN_SCALE);
}

#[test]
fn perlin_lut_is_continuous_and_displaces_coordinates() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::PerlinDisplacement,
            perlin_octaves: 4,
            perlin_amplitude: 0.5,
            perlin_scale: 1.0,
            ..MappingSpec::default()
        }),
        base: 180,
        ..Config::default()
    };
    let lut = WarpLut::new(800, 600, (800, 600), cfg);
    let mut moved = 0usize;
    for j in 0..lut.rows {
        let y = (j * 8).min(599) as f64;
        for i in 0..lut.cols {
            let x = (i * 8).min(799) as f64;
            let at = j * lut.cols + i;
            assert!(lut.sx[at].is_finite() && lut.sy[at].is_finite());
            assert!(lut.level[at] >= 0.0 && lut.level[at].is_finite());
            if i + 1 < lut.cols {
                let dx = (lut.sx[at + 1] - lut.sx[at]).abs();
                let dy = (lut.sy[at + 1] - lut.sy[at]).abs();
                assert!(dx < 8.0 * 8.0 && dy < 8.0 * 8.0, "jump at {i},{j}: {dx},{dy}");
            }
            if (lut.sx[at] as f64 - x).abs() > 0.5 || (lut.sy[at] as f64 - y).abs() > 0.5 {
                moved += 1;
            }
        }
    }
    assert!(
        moved > lut.cols * lut.rows / 2,
        "perlin mapping should displace most nodes (moved {moved})"
    );
}

#[test]
fn perlin_parameters_change_the_warp() {
    use crate::Mapping;
    let spec = MappingSpec {
        mapping: Mapping::PerlinDisplacement,
        perlin_octaves: 4,
        perlin_amplitude: 0.5,
        perlin_scale: 1.0,
        ..MappingSpec::default()
    };
    let base = Config {
        mappings: MappingChain::single(spec),
        ..Config::default()
    };
    let a = WarpLut::new(320, 240, (320, 240), base);
    let more_octaves = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                perlin_octaves: 8,
                ..spec
            }),
            ..base
        },
    );
    let stronger = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                perlin_amplitude: 1.0,
                ..spec
            }),
            ..base
        },
    );
    let finer = WarpLut::new(
        320,
        240,
        (320, 240),
        Config {
            mappings: MappingChain::single(MappingSpec {
                perlin_scale: 4.0,
                ..spec
            }),
            ..base
        },
    );
    let at = (a.rows / 2 + 2) * a.cols + a.cols / 2 + 3;
    let differs = |b: &WarpLut| {
        (b.sx[at] - a.sx[at]).abs() > 0.5 || (b.sy[at] - a.sy[at]).abs() > 0.5
    };
    assert!(differs(&more_octaves), "octaves did not change the warp");
    assert!(differs(&stronger), "amplitude did not change the warp");
    assert!(differs(&finer), "scale did not change the warp");
}

#[test]
fn sinusoidal_phase_shifts_the_wave() {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let p = SinusoidalProfile::new(0.25, 1.0, 250);
    assert_eq!(p.phase, 0.0);
    assert!((p.factor_at(0.0) - 1.0).abs() < 1e-12);

    // The sine argument is (d / base) * scale - phase.
    let shifted = p.with_phase(FRAC_PI_2);
    assert!((shifted.factor_at(0.0) - 0.75).abs() < 1e-12);
    let backward = p.with_phase(-FRAC_PI_2);
    assert!((backward.factor_at(0.0) - 1.25).abs() < 1e-12);

    // 2π is the same as 0.
    let full = p.with_phase(TAU);
    for d in [0.0, 100.0, 375.0, 750.0] {
        assert!((full.factor_at(d) - p.factor_at(d)).abs() < 1e-9);
    }

    // Source coordinates depend on the phase; the centre stays anchored.
    let period = (1000, 800);
    let (cx, cy) = (500.0, 400.0);
    let a = p.source(cx + 200.0, cy + 100.0, cx, cy, period);
    let b = shifted.source(cx + 200.0, cy + 100.0, cx, cy, period);
    assert!((a.0 - b.0).abs() > 1e-6 || (a.1 - b.1).abs() > 1e-6);
    let (sx, sy, _) = shifted.source(cx, cy, cx, cy, period);
    assert!((sx - 500.0).abs() < 1e-9 && (sy - 400.0).abs() < 1e-9);

    // The angle variant honours the phase too.
    let p45 = SinusoidalProfile::with_angle(0.25, 1.0, 250, 45.0);
    let p45p = p45.with_phase(FRAC_PI_2);
    assert!((p45.factor_at(0.0) - 1.0).abs() < 1e-12);
    assert!((p45p.factor_at(0.0) - 0.75).abs() < 1e-12);
}

#[test]
fn sinusoidal_phase_changes_the_lut() {
    use crate::Mapping;
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Sinusoidal,
            sinusoidal_amplitude: 0.25,
            sinusoidal_scale: 1.0,
            sinusoidal_cycle: 1.0,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let a = WarpLut::new_with_animation(320, 240, (320, 240), cfg, 0.0);
    // 0.25 s at 1 cycle/s = π/2 phase.
    let b = WarpLut::new_with_animation(320, 240, (320, 240), cfg, 0.25);
    let at = (a.rows / 2) * a.cols + a.cols / 2 + 3;
    assert!(
        (a.sx[at] - b.sx[at]).abs() > 0.1 || (a.sy[at] - b.sy[at]).abs() > 0.1,
        "phase did not change the LUT"
    );
}

#[test]
fn mapping_chain_composes_in_visual_order() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::warp::MappingChainEval;
    use crate::Mapping;
    let (w, h) = (800usize, 600usize);
    let (cx, cy) = (400.0f64, 300.0f64);
    let period = (800usize, 600usize);
    let radius = (cx * cx + cy * cy).sqrt();
    let k = radius / 2.0;
    let cfg = Config {
        base: 180,
        mappings: MappingChain::try_from_slice(&[
            MappingSpec::new(Mapping::Hyperbolic),
            MappingSpec {
                mapping: Mapping::Sinusoidal,
                sinusoidal_amplitude: 0.2,
                sinusoidal_scale: 1.0,
                ..MappingSpec::default()
            },
        ])
        .unwrap(),
        ..Config::default()
    };
    let eval = MappingChainEval::new(w, h, &cfg);
    let (px, py) = (523.0, 271.0);
    let dx = px - cx;
    let dy = py - cy;
    // Visual order [Hyperbolic, Sinusoidal] means the sampling coordinate is
    // Hyperbolic(Sinusoidal(p)).
    let s_off = SinusoidalProfile::new(0.2, 1.0, 180).offset(dx, dy);
    let (hx, hy, _) = crate::warp::hyperbolic_map(s_off.0, s_off.1, radius, k);
    let (ox, oy) = eval.offset(dx, dy);
    assert!((ox - hx).abs() < 1e-9 && (oy - hy).abs() < 1e-9);
    let (sx, sy, _) = eval.source(px, py, cx, cy, period);
    assert!((sx - (period.0 as f64 / 2.0 + hx)).abs() < 1e-9);
    assert!((sy - (period.1 as f64 / 2.0 + hy)).abs() < 1e-9);

    // Reversing the list gives a different coordinate.
    let reversed = Config {
        mappings: MappingChain::try_from_slice(&[
            MappingSpec {
                mapping: Mapping::Sinusoidal,
                sinusoidal_amplitude: 0.2,
                sinusoidal_scale: 1.0,
                ..MappingSpec::default()
            },
            MappingSpec::new(Mapping::Hyperbolic),
        ])
        .unwrap(),
        ..cfg
    };
    let rev_eval = MappingChainEval::new(w, h, &reversed);
    let (rox, roy) = rev_eval.offset(dx, dy);
    assert!((ox - rox).abs() > 1e-6 || (oy - roy).abs() > 1e-6);

    // Linear entries are the identity: [Linear, Hyperbolic] == [Hyperbolic].
    let with_linear = Config {
        mappings: MappingChain::try_from_slice(&[
            MappingSpec::new(Mapping::Linear),
            MappingSpec::new(Mapping::Hyperbolic),
        ])
        .unwrap(),
        ..Config::default()
    };
    let lin_eval = MappingChainEval::new(w, h, &with_linear);
    let single = MappingChainEval::new(w, h, &Config::with_mapping(Mapping::Hyperbolic));
    assert_eq!(lin_eval.offset(dx, dy), single.offset(dx, dy));
}

#[test]
fn spin_rotates_the_whole_field() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::warp::MappingChainEval;
    use crate::Mapping;
    let (w, h) = (800usize, 600usize);
    let (cx, cy) = (400.0f64, 300.0f64);
    let period = (800usize, 600usize);
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Spin,
            spin_rate: 0.25, // one quarter turn per second
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let (px, py) = (610.0f64, 260.0f64);
    let dx = px - cx;
    let dy = py - cy;
    let eval0 = MappingChainEval::new_with_animation(w, h, &cfg, 0.0);
    let eval_quarter = MappingChainEval::new_with_animation(w, h, &cfg, 1.0);
    let eval_full = MappingChainEval::new_with_animation(w, h, &cfg, 4.0);
    let (ox, oy) = eval0.offset(dx, dy);
    assert_eq!((ox, oy), (dx, dy), "rate 0 / time 0 is the identity");
    let (qx, qy) = eval_quarter.offset(dx, dy);
    // 1 s at 0.25 rotations/s = +90 degrees: (ox, oy) -> (-oy, ox).
    assert!((qx - (-oy)).abs() < 1e-9, "qx {qx} vs {}", -oy);
    assert!((qy - ox).abs() < 1e-9, "qy {qy} vs {ox}");
    let (fx, fy) = eval_full.offset(dx, dy);
    assert!(
        (fx - ox).abs() < 1e-9 && (fy - oy).abs() < 1e-9,
        "one full turn is identity"
    );

    // Pure rotation keeps the Jacobian singular values at 1 (mip level 0).
    let (_, _, l0) = eval0.source(px, py, cx, cy, period);
    let (_, _, lq) = eval_quarter.source(px, py, cx, cy, period);
    assert_eq!(l0, 0.0);
    assert_eq!(lq, 0.0);

    // A static spin mapping (rate 0) is unaffected by time.
    let static_cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Spin,
            spin_rate: 0.0,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let a = MappingChainEval::new_with_animation(w, h, &static_cfg, 0.0);
    let b = MappingChainEval::new_with_animation(w, h, &static_cfg, 0.75);
    assert_eq!(a.offset(dx, dy), b.offset(dx, dy));

    // Rates above the 0.25 maximum are clamped.
    let over_cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Spin,
            spin_rate: 2.0,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let clamped = MappingChainEval::new_with_animation(w, h, &over_cfg, 1.0);
    let (cx_out, cy_out) = clamped.offset(dx, dy);
    assert!((cx_out - qx).abs() < 1e-9 && (cy_out - qy).abs() < 1e-9);
}

#[test]
fn perlin_3d_z_changes_the_noise_and_mapping_offset() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::warp::{MappingChainEval, PerlinProfile};
    use crate::Mapping;
    let p = PerlinProfile::new(4, 0.5, 1.0, 180);
    let (a0, b0) = p.displacement_at(37.0, -21.0, 0.0);
    let (a1, b1) = p.displacement_at(37.0, -21.0, 0.7);
    assert!(
        (a0 - a1).abs() > 1e-6 || (b0 - b1).abs() > 1e-6,
        "z must change the 3D Perlin field"
    );
    let cfg = Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::PerlinDisplacement,
            perlin_rate: 0.5,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };
    let t0 = MappingChainEval::new_with_animation(800, 600, &cfg, 0.0);
    let t1 = MappingChainEval::new_with_animation(800, 600, &cfg, 0.5);
    let (x0, y0) = t0.offset(37.0, -21.0);
    let (x1, y1) = t1.offset(37.0, -21.0);
    assert!(
        (x0 - x1).abs() > 1e-6 || (y0 - y1).abs() > 1e-6,
        "animation time must move the Perlin sampling plane"
    );
}

#[test]
fn hyperbolic_scale_stretches_pole_distance() {
    use crate::Mapping;
    let (w, h) = (800usize, 600usize);
    let base = Config::with_mapping(Mapping::Hyperbolic);
    let scaled = Config {
        mappings: crate::config::MappingChain::single(crate::config::MappingSpec {
            mapping: Mapping::Hyperbolic,
            hyperbolic_scale: 2.0,
            ..crate::config::MappingSpec::default()
        }),
        ..Config::default()
    };
    let a = crate::warp::MappingChainEval::new_with_animation(w, h, &base, 0.0);
    let b = crate::warp::MappingChainEval::new_with_animation(w, h, &scaled, 0.0);
    let (ox, oy) = a.offset(300.0, 200.0);
    let (qx, qy) = b.offset(300.0, 200.0);
    assert!(
        (ox - qx).abs() > 1e-6 || (oy - qy).abs() > 1e-6,
        "hyperbolic_scale must change the mapping"
    );
    // The centre stays fixed.
    assert_eq!(a.offset(0.0, 0.0), b.offset(0.0, 0.0));
}

#[test]
fn zoom_factor_static_and_oscillating() {
    use crate::warp::zoom_factor;
    // Rate 0: the amplitude is applied directly.
    assert_eq!(zoom_factor(1.5, 0.0, 0.0), 1.5);
    assert_eq!(zoom_factor(2.0, 0.0, 12.34), 2.0);
    assert_eq!(zoom_factor(0.5, 0.0, 12.34), 0.5);
    // Rate 1 Hz: starts at 1.0, reaches the amplitude at 0.5 s, returns at 1 s.
    assert!((zoom_factor(2.0, 1.0, 0.0) - 1.0).abs() < 1e-12);
    assert!((zoom_factor(2.0, 1.0, 0.25) - 1.5).abs() < 1e-12);
    assert!((zoom_factor(2.0, 1.0, 0.5) - 2.0).abs() < 1e-12);
    assert!((zoom_factor(2.0, 1.0, 1.0) - 1.0).abs() < 1e-12);
    // Amplitude below 1 oscillates between 1.0 and the amplitude.
    assert!((zoom_factor(0.5, 1.0, 0.5) - 0.5).abs() < 1e-12);
    assert!((zoom_factor(0.5, 1.0, 0.25) - 0.75).abs() < 1e-12);
    // Clamping of amplitude and rate.
    assert_eq!(zoom_factor(99.0, 0.0, 0.0), 2.0);
    assert_eq!(zoom_factor(0.0, 0.0, 0.0), 0.5);
    assert!((zoom_factor(1.5, 99.0, 0.5) - zoom_factor(1.5, 1.0, 0.5)).abs() < 1e-12);
}

#[test]
fn zoom_maps_offsets_and_mip_level() {
    use crate::config::{MappingChain, MappingSpec};
    use crate::warp::MappingChainEval;
    use crate::Mapping;
    let (w, h) = (800usize, 600usize);
    let (cx, cy) = (400.0f64, 300.0f64);
    let period = (800usize, 600usize);
    let make = |amp: f64, rate: f64| Config {
        mappings: MappingChain::single(MappingSpec {
            mapping: Mapping::Zoom,
            zoom_amplitude: amp,
            zoom_rate: rate,
            ..MappingSpec::default()
        }),
        ..Config::default()
    };

    // Static 2.0: offsets from the centre are halved (2x zoom in), level 0.
    let eval = MappingChainEval::new_with_animation(w, h, &make(2.0, 0.0), 0.0);
    let (sx, sy, level) = eval.source(cx + 100.0, cy - 50.0, cx, cy, period);
    assert!((sx - (cx + 50.0)).abs() < 1e-9);
    assert!((sy - (cy - 25.0)).abs() < 1e-9);
    assert_eq!(level, 0.0);

    // Static 0.5: offsets are doubled (2x zoom out), mip level log2(2) = 1.
    let eval = MappingChainEval::new_with_animation(w, h, &make(0.5, 0.0), 0.0);
    let (sx, sy, level) = eval.source(cx + 100.0, cy - 50.0, cx, cy, period);
    assert!((sx - (cx + 200.0)).abs() < 1e-9);
    assert!((sy - (cy - 100.0)).abs() < 1e-9);
    assert!((level - 1.0).abs() < 1e-6);

    // Rate 1 Hz: at t = 0.5 s the factor reaches amplitude 2.0.
    let eval = MappingChainEval::new_with_animation(w, h, &make(2.0, 1.0), 0.5);
    let (sx, sy, _) = eval.source(cx + 100.0, cy, cx, cy, period);
    assert!((sx - (cx + 50.0)).abs() < 1e-9);
    assert!((sy - cy).abs() < 1e-9);
    // At t = 0 the factor is 1.0.
    let eval = MappingChainEval::new_with_animation(w, h, &make(2.0, 1.0), 0.0);
    let (sx, sy, _) = eval.source(cx + 100.0, cy, cx, cy, period);
    assert!((sx - (cx + 100.0)).abs() < 1e-9);
    assert!((sy - cy).abs() < 1e-9);
}
