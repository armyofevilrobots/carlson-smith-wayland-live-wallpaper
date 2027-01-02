use crate::config::subdivision_factor;

#[test]
fn subdivision_factor_endpoints() {
    use crate::SubdivisionStrategy;
    let (w, h) = (800.0, 600.0);
    let at = |s, x: f64, y: f64| subdivision_factor(s, x, y, w, w, h);
    // Top-left corner and screen centre.
    assert!(at(SubdivisionStrategy::SymmetricIn, 0.0, 0.0) < 1e-9);
    assert!((at(SubdivisionStrategy::SymmetricIn, w / 2.0, h / 2.0) - 1.0).abs() < 1e-9);
    assert!((at(SubdivisionStrategy::SymmetricOut, 0.0, 0.0) - 1.0).abs() < 1e-9);
    assert!(at(SubdivisionStrategy::SymmetricOut, w / 2.0, h / 2.0) < 1e-9);
    // Same radial ramp as radius/radius-inv.
    for (x, y) in [(0.0, 0.0), (100.0, 50.0), (400.0, 300.0), (800.0, 600.0)] {
        assert!(
            (at(SubdivisionStrategy::SymmetricIn, x, y)
                - at(SubdivisionStrategy::RadiusInv, x, y))
            .abs()
                < 1e-12
        );
        assert!(
            (at(SubdivisionStrategy::SymmetricOut, x, y)
                - at(SubdivisionStrategy::Radius, x, y))
            .abs()
                < 1e-12
        );
    }
}

#[test]
fn tri_mirror_uses_full_probability() {
    use crate::SubdivisionStrategy;
    assert_eq!(
        subdivision_factor(SubdivisionStrategy::TriMirror, 0.0, 0.0, 800.0, 800.0, 600.0),
        1.0
    );
    assert_eq!(
        subdivision_factor(SubdivisionStrategy::TriMirror, 400.0, 300.0, 800.0, 800.0, 600.0),
        1.0
    );
}
