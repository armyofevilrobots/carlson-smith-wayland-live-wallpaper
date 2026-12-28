use crate::config::Config;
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
    let cfg = Config { mapping: Mapping::Gravity, ..Config::default() };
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
    let base = Config { mapping: Mapping::Gravity, ..Config::default() };
    let a = WarpLut::new(320, 240, (320, 240), base);
    let deeper = WarpLut::new(
        320,
        240,
        (320, 240),
        Config { gravity_depth: base.gravity_depth + 4.0, ..base },
    );
    let swirled = WarpLut::new(
        320,
        240,
        (320, 240),
        Config { gravity_swirl: base.gravity_swirl - 1.0, ..base },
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
    // Example: 250px tiles, amplitude 0.5, scale k = 1.0.
    let p = SinusoidalProfile::new(0.5, 1.0, 250);
    assert!((p.factor_at(0.0) - 1.0).abs() < 1e-12);
    // With the screen centre on a tile boundary, the second tile's centre is
    // 1.5 tiles out and the outside edge of the third is 3 tiles out.
    assert!((p.factor_at(1.5 * 250.0) - 1.4987).abs() < 1e-3);
    assert!((p.factor_at(3.0 * 250.0) - 1.0706).abs() < 1e-3);
    for r in [0.0f64, 37.0, 125.0, 250.0, 375.0, 500.0, 750.0, 1000.0, 2500.0] {
        let expect = 1.0 + 0.5 * ((r / 250.0) * 1.0).sin();
        assert!((p.factor_at(r) - expect).abs() < 1e-12, "r={r}");
    }

    // Negative amplitude swaps the magnified and compressed rings.
    let neg = SinusoidalProfile::new(-0.5, 1.0, 250);
    assert!((neg.factor_at(125.0) - (1.0 - 0.5 * 0.5_f64.sin())).abs() < 1e-12);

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
    let p = SinusoidalProfile::new(0.5, 1.0, 250);
    let period = (1000, 800);
    let (cx, cy) = (500.0, 400.0);
    for r in [0.0, 10.0, 125.0, 250.0, 375.0, 500.0, 750.0, 1000.0] {
        let (_, _, level) = p.source(cx + r, cy, cx, cy, period);
        let f = 1.0 + 0.5 * (r / 250.0).sin();
        let df = 0.5 * (r / 250.0).cos() / 250.0;
        let radial = f + r * df;
        let expect = f.abs().max(radial.abs()).max(1.0).log2() as f32;
        assert!((level - expect).abs() < 1e-5, "r={r}: {level} vs {expect}");
    }
    // In the compressed band the mip level is positive.
    let (_, _, level) = p.source(cx + 375.0, cy, cx, cy, period);
    assert!(level > 0.5, "expected minification in the compressed band, got {level}");
}

#[test]
fn sinusoidal_lut_is_continuous_and_minifies_in_bands() {
    use crate::Mapping;
    let cfg = Config {
        mapping: Mapping::Sinusoidal,
        sinusoidal_amplitude: 0.5,
        sinusoidal_scale: 1.0,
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
    // Centre is 1:1; a node ~1.5 tiles out (base 128) is minified.
    let center = (lut.rows / 2) * lut.cols + lut.cols / 2;
    assert!(lut.level[center] < 0.05, "centre should be 1:1, got {}", lut.level[center]);
    let at = (lut.rows / 2) * lut.cols + (lut.cols / 2 + 24);
    assert!(lut.level[at] > 0.4, "expected minification at node, got {}", lut.level[at]);
}

#[test]
fn sinusoidal_parameters_change_the_warp() {
    use crate::{Config, Mapping};
    let base = Config { mapping: Mapping::Sinusoidal, ..Config::default() };
    let a = WarpLut::new(320, 240, (320, 240), base);
    let stronger = WarpLut::new(
        320,
        240,
        (320, 240),
        Config { sinusoidal_amplitude: 0.9, ..base },
    );
    let faster = WarpLut::new(
        320,
        240,
        (320, 240),
        Config { sinusoidal_scale: 2.0, ..base },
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
fn warp_preserves_colors() {
    // A uniform, asymmetric color must come out unchanged: any channel
    // swap (R<->B) would turn 0x804020 into 0x204080.
    let (w, h) = (64, 64);
    let color = 0xFF80_4020u32;
    let src = vec![color; w * h * 4]; // supersampled source
    let cfg = crate::Config {
        mapping: crate::Mapping::Hyperbolic,
        ..crate::Config::default()
    };
    let lut = WarpLut::new(w, h, (w, h), cfg);
    let mut out = vec![0u32; w * h];
    warp_image(&WarpMips::from_ss(&src, w, h), &lut, &mut out, w, h);
    assert!(out.iter().all(|&c| c == color), "color changed under the warp");
}

#[test]
fn warp_is_sharp_at_the_centre_and_minified_at_the_edges() {
    // Wide canvas: the disk circumscribes the screen, so the left/right
    // edge midpoints approach the ideal points and compress strongly.
    let cfg = crate::Config {
        mapping: crate::Mapping::Hyperbolic,
        ..crate::Config::default()
    };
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
