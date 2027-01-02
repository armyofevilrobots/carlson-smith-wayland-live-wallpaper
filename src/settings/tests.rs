use super::*;

#[test]
fn settings_toml_round_trip() {
    let mut s = Settings::default();
    s.theme = Some("nord-dark".into());
    s.probability = 0.75;
    s.exclude = vec!["+".into(), "-".into()];
    s.gui.size = Some([420.0, 620.0]);
    s.gui.positions.insert("DP-1".into(), [10.0, 20.0]);
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(back.theme.as_deref(), Some("nord-dark"));
    assert_eq!(back.probability, 0.75);
    assert_eq!(back.exclude, vec!["+", "-"]);
    assert_eq!(back.gui.size, Some([420.0, 620.0]));
    assert_eq!(back.gui.positions.get("DP-1"), Some(&[10.0, 20.0]));
}

#[test]
fn accordion_state_round_trips_as_its_own_section() {
    let mut s = Settings::default();
    s.accordions.insert("appearance".into(), true);
    s.accordions.insert("advanced".into(), false);
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("[accordions]"), "expected an [accordions] table:\n{text}");
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(back.accordions.get("appearance"), Some(&true));
    assert_eq!(back.accordions.get("advanced"), Some(&false));
}

#[test]
fn missing_fields_fall_back_to_defaults() {
    let s: Settings = toml::from_str("probability = 0.2\n").unwrap();
    assert_eq!(s.probability, 0.2);
    assert_eq!(s.tile_size, 180);
    assert_eq!(s.subdivision_strategy, "symmetric-out");
    assert_eq!(s.theme.as_deref(), Some("nord-dark"));
    assert_eq!(s.rotation_rate, 5);
    assert_eq!(s.resorption_rate, 3);
    assert_eq!(s.mutation_rate, 5);
    assert_eq!(s.rotation_type, "continuous");
    assert_eq!(s.exclude, vec!["+".to_string(), "+!".to_string()]);
    assert!(s.hex_exclude.is_empty());
    assert_eq!(s.gui.size, Some([564.0, 852.0]));
    assert!(s.mappings.is_empty(), "serde defaults wait for migrate to add the default mapping");
    let migrated = Settings::from_toml_str("probability = 0.2\n").unwrap();
    assert_eq!(migrated.mappings, vec![MappingSpec::default()]);
}

/// The captured starting configuration: every user-adjustable option has the
/// same value in `Settings::default()`, in serde's missing-field defaults, and
/// (where applicable) in `truchet::Config::default()`.
#[test]
fn defaults_capture_the_desired_configuration() {
    let s = Settings::default();
    assert_eq!(s.theme.as_deref(), Some("nord-dark"));
    assert_eq!(s.fg, None);
    assert_eq!(s.bg, None);
    assert_eq!(s.subdivision_strategy, "symmetric-out");
    assert_eq!(s.tiling, Tiling::CarlsonSmith);
    assert_eq!(s.tri_mirror_radius, 4.0);
    assert_eq!(Config::default().tiling, Tiling::CarlsonSmith);
    assert_eq!(Config::default().tri_mirror_radius, 4.0);
    assert_eq!(s.mappings, vec![MappingSpec::default()]);
    let spec = s.mappings[0];
    assert_eq!(spec.mapping, Mapping::Linear);
    assert_eq!(spec.hyperbolic_scale, 1.0);
    assert_eq!(spec.gravity_radius, 0.2);
    assert_eq!(spec.gravity_depth, 3.0);
    assert_eq!(spec.gravity_swirl, 1.2);
    assert_eq!(spec.spin_rate, 0.0);
    assert_eq!(spec.zoom_amplitude, 1.5);
    assert_eq!(spec.zoom_rate, 0.0);
    assert_eq!(spec.sinusoidal_amplitude, 0.25);
    assert_eq!(spec.sinusoidal_scale, 1.0);
    assert_eq!(spec.sinusoidal_angle, 0.0);
    assert_eq!(spec.perlin_octaves, 4);
    assert_eq!(spec.perlin_amplitude, 0.5);
    assert_eq!(spec.perlin_scale, 1.0);
    assert_eq!(spec.sinusoidal_cycle, 0.0);
    assert_eq!(s.probability, 0.9);
    assert_eq!(s.tile_size, 180);
    assert_eq!(s.passes, 3);
    assert_eq!(s.rotation_rate, 5);
    assert_eq!(s.rotation_type, "continuous");
    assert_eq!(s.resorption_rate, 3);
    assert_eq!(s.resorption_type, "continuous");
    assert_eq!(s.mutation_rate, 5);
    assert_eq!(s.mutation_type, "continuous");
    assert_eq!(s.exclude, vec!["+".to_string(), "+!".to_string()]);
    assert_eq!(Config::default().excluded_inverse, 1u16 << 9);
    assert!(!s.debug_tiles);
    assert!(!s.outline_hex_tiles);
    assert!(!s.follow_dux_theme);
    assert_eq!(s.retry_callback_delay, 30.0);
    assert!(s.show_settings_on_bg_click);
    assert!(s.show_taskbar_icon);
    assert_eq!(s.gui.size, Some([564.0, 852.0]));
    assert_eq!(s.config_version, Settings::CURRENT_VERSION);

    // Serde defaults for a config with every key missing agree.
    let serde_defaults: Settings = toml::from_str("").unwrap();
    assert_eq!(serde_defaults.theme.as_deref(), Some("nord-dark"));
    assert_eq!(serde_defaults.subdivision_strategy, "symmetric-out");
    assert_eq!(serde_defaults.tiling, Tiling::CarlsonSmith);
    assert_eq!(serde_defaults.tri_mirror_radius, 4.0);
    assert_eq!(serde_defaults.probability, 0.9);
    assert_eq!(serde_defaults.tile_size, 180);
    assert_eq!(serde_defaults.passes, 3);
    assert_eq!(serde_defaults.rotation_rate, 5);
    assert_eq!(serde_defaults.rotation_type, "continuous");
    assert_eq!(serde_defaults.resorption_rate, 3);
    assert_eq!(serde_defaults.resorption_type, "continuous");
    assert_eq!(serde_defaults.mutation_rate, 5);
    assert_eq!(serde_defaults.mutation_type, "continuous");
    assert_eq!(serde_defaults.exclude, vec!["+".to_string(), "+!".to_string()]);
    assert!(!serde_defaults.outline_hex_tiles);
    assert_eq!(serde_defaults.gui.size, Some([564.0, 852.0]));
    // Migration turns an empty/legacy config into one default mapping.
    let migrated = Settings::from_toml_str("").unwrap();
    assert_eq!(migrated.mappings, vec![MappingSpec::default()]);

    // The resolved render Config matches too.
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.base, 180);
    assert_eq!(cfg.passes, 3);
    assert_eq!(cfg.probability, 0.9);
    assert_eq!(cfg.subdivision_strategy, SubdivisionStrategy::SymmetricOut);
    assert_eq!(cfg.mappings.as_slice(), &[MappingSpec::default()]);
    assert_eq!(cfg.excluded, 1u16 << 9); // "+"
    assert_eq!((cfg.fg, cfg.bg), (0xFF2E3440, 0xFF3B4252));

    let direct = Config::default();
    assert_eq!(direct.base, 180);
    assert_eq!(direct.probability, 0.9);
    assert_eq!(direct.subdivision_strategy, SubdivisionStrategy::SymmetricOut);
    assert_eq!(direct.excluded, 1u16 << 9);
    assert_eq!(direct.mappings.as_slice(), &[MappingSpec::default()]);
}

/// `subdivision_strategy` round-trips, and the old `gradient` key is still
/// accepted (the daemon used to be launched with `--gradient`).
#[test]
fn subdivision_strategy_round_trips_and_accepts_legacy_gradient_key() {
    let s: Settings = toml::from_str("subdivision_strategy = \"symmetric-in\"\n").unwrap();
    assert_eq!(s.subdivision_strategy, "symmetric-in");
    let s: Settings = toml::from_str("gradient = \"radius\"\n").unwrap();
    assert_eq!(s.subdivision_strategy, "radius");
    let text = toml::to_string_pretty(&s).unwrap();
    assert!(text.contains("subdivision_strategy"), "expected the new key:\n{text}");
    assert!(!text.contains("gradient"), "the old key must not be written:\n{text}");
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(back.subdivision_strategy, "radius");
}

#[test]
fn symmetric_subdivision_strategies_parse() {
    for name in ["symmetric-in", "symmetric-out"] {
        let s = subdivision_strategy_from_name(name);
        assert!(s.is_symmetric());
        assert_eq!(subdivision_strategy_name(s), name);
    }
    assert!(!subdivision_strategy_from_name("radius-inv").is_symmetric());
    assert!(!subdivision_strategy_from_name("none").is_symmetric());
    assert_eq!(
        subdivision_strategy_name(subdivision_strategy_from_name("tri-mirror")),
        "tri-mirror"
    );
}

#[test]
fn tri_mirror_is_hex_only_and_falls_back_to_symmetric_in() {
    use crate::settings::SubdivisionStrategy;
    let mut s = Settings::default();
    s.tiling = Tiling::HexagonalCarlsonSmith;
    s.subdivision_strategy = "tri-mirror".into();
    assert_eq!(
        s.to_config().unwrap().subdivision_strategy,
        SubdivisionStrategy::TriMirror
    );
    assert_eq!(s.subdivision_strategy, "tri-mirror");

    // Switching back to square Carlson-Smith maps tri-mirror to symmetric-in.
    s.tiling = Tiling::CarlsonSmith;
    assert_eq!(
        s.to_config().unwrap().subdivision_strategy,
        SubdivisionStrategy::SymmetricIn
    );
    s.clamp_values();
    assert_eq!(s.subdivision_strategy, "symmetric-in");

    // A file with square tiling + tri-mirror is normalised on load.
    let loaded = Settings::from_toml_str(
        "config_version = 5\ntiling = \"carlson-smith\"\nsubdivision_strategy = \"tri-mirror\"\n",
    )
    .unwrap();
    assert_eq!(loaded.subdivision_strategy, "symmetric-in");

    // tri-mirror-radius is also hex-only and falls back identically.
    let mut s = Settings::default();
    s.tiling = Tiling::HexagonalCarlsonSmith;
    s.subdivision_strategy = "tri-mirror-radius".into();
    s.tri_mirror_radius = 2.5;
    assert_eq!(
        s.to_config().unwrap().subdivision_strategy,
        SubdivisionStrategy::TriMirrorRadius
    );
    assert_eq!(s.to_config().unwrap().tri_mirror_radius, 2.5);
    s.tiling = Tiling::CarlsonSmith;
    assert_eq!(
        s.to_config().unwrap().subdivision_strategy,
        SubdivisionStrategy::SymmetricIn
    );
    s.clamp_values();
    assert_eq!(s.subdivision_strategy, "symmetric-in");
    assert_eq!(s.tri_mirror_radius, 2.5);

    // Radius is clamped to 0.25..=16.0.
    s.tri_mirror_radius = 0.01;
    s.clamp_values();
    assert_eq!(s.tri_mirror_radius, 0.25);
    s.tri_mirror_radius = 99.0;
    s.clamp_values();
    assert_eq!(s.tri_mirror_radius, 16.0);
}

#[test]
fn gravity_parameters_round_trip_and_default() {
    let s = Settings::from_toml_str("mapping = \"gravity\"\n").unwrap();
    assert_eq!(s.mappings.len(), 1);
    assert_eq!(s.mappings[0].mapping, Mapping::Gravity);
    assert_eq!(s.mappings[0].gravity_radius, 0.2);
    assert_eq!(s.mappings[0].gravity_depth, 3.0);
    assert_eq!(s.mappings[0].gravity_swirl, 1.2);

    let mut s = Settings::default();
    s.mappings[0].mapping = Mapping::Gravity;
    s.mappings[0].gravity_radius = 0.35;
    s.mappings[0].gravity_depth = 5.5;
    s.mappings[0].gravity_swirl = -0.8;
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(
        (
            back.mappings[0].gravity_radius,
            back.mappings[0].gravity_depth,
            back.mappings[0].gravity_swirl
        ),
        (0.35, 5.5, -0.8)
    );
}

#[test]
fn spin_and_hyperbolic_scale_are_clamped() {
    let mut spec = MappingSpec::new(Mapping::Spin);
    spec.spin_rate = 0.125;
    spec.clamp();
    assert_eq!(spec.spin_rate, 0.125);
    spec.spin_rate = 0.001;
    spec.clamp();
    assert_eq!(spec.spin_rate, 0.001);
    spec.spin_rate = 99.0;
    spec.clamp();
    assert_eq!(spec.spin_rate, 0.25);
    spec.spin_rate = -1.0;
    spec.clamp();
    assert_eq!(spec.spin_rate, 0.0);

    let mut spec = MappingSpec::new(Mapping::Hyperbolic);
    assert_eq!(spec.hyperbolic_scale, 1.0);
    spec.hyperbolic_scale = 2.0;
    spec.clamp();
    assert_eq!(spec.hyperbolic_scale, 2.0);
    spec.hyperbolic_scale = 0.01;
    spec.clamp();
    assert_eq!(spec.hyperbolic_scale, 0.1);
    spec.hyperbolic_scale = 99.0;
    spec.clamp();
    assert_eq!(spec.hyperbolic_scale, 10.0);

    // Loading a legacy flat config clamps the same way.
    let s = Settings::from_toml_str("mapping = \"spin\"\nspin_rate = 0.5\n").unwrap();
    assert_eq!(s.mappings[0].spin_rate, 0.25);
    let s = Settings::from_toml_str("mapping = \"hyperbolic\"\nhyperbolic_scale = 99.0\n").unwrap();
    assert_eq!(s.mappings[0].hyperbolic_scale, 10.0);
    // A new [[mappings]] entry can set them per mapping.
    let s = Settings::from_toml_str(
        "[[mappings]]\nmapping = \"spin\"\nspin_rate = 0.125\n[[mappings]]\nmapping = \"hyperbolic\"\nhyperbolic_scale = 2.0\n",
    )
    .unwrap();
    assert_eq!(s.mappings.len(), 2);
    assert_eq!(s.mappings[0].spin_rate, 0.125);
    assert_eq!(s.mappings[1].hyperbolic_scale, 2.0);
}

#[test]
fn zoom_parameters_round_trip_and_are_clamped() {
    let spec = MappingSpec::default();
    assert_eq!(spec.zoom_amplitude, 1.5);
    assert_eq!(spec.zoom_rate, 0.0);

    let s = Settings::from_toml_str(
        "[[mappings]]\nmapping = \"zoom\"\nzoom_amplitude = 2.0\nzoom_rate = 0.5\n",
    )
    .unwrap();
    assert_eq!(s.mappings[0].mapping, Mapping::Zoom);
    assert_eq!(s.mappings[0].zoom_amplitude, 2.0);
    assert_eq!(s.mappings[0].zoom_rate, 0.5);
    let back = Settings::from_toml_str(&s.to_toml_string().unwrap()).unwrap();
    assert_eq!(back.mappings[0].zoom_amplitude, 2.0);
    assert_eq!(back.mappings[0].zoom_rate, 0.5);

    let mut spec = MappingSpec::new(Mapping::Zoom);
    spec.zoom_amplitude = 99.0;
    spec.zoom_rate = 99.0;
    spec.clamp();
    assert_eq!(spec.zoom_amplitude, 2.0);
    assert_eq!(spec.zoom_rate, 1.0);
    spec.zoom_amplitude = 0.0;
    spec.zoom_rate = 0.001;
    spec.clamp();
    assert_eq!(spec.zoom_amplitude, 0.5);
    assert_eq!(spec.zoom_rate, 0.05);
    spec.zoom_rate = 0.0;
    spec.clamp();
    assert_eq!(spec.zoom_rate, 0.0);
}

#[test]
fn perlin_rate_round_trips_and_is_limited() {
    let spec = MappingSpec::default();
    assert_eq!(spec.perlin_rate, 0.0);
    let mut spec = MappingSpec::new(Mapping::PerlinDisplacement);
    spec.perlin_rate = 99.0;
    spec.clamp();
    assert_eq!(spec.perlin_rate, 5.0);
    spec.perlin_rate = -1.0;
    spec.clamp();
    assert_eq!(spec.perlin_rate, 0.0);
    let s = Settings::from_toml_str(
        "[[mappings]]\nmapping = \"perlin-displacement\"\nperlin_rate = 1.25\n",
    )
    .unwrap();
    assert_eq!(s.mappings[0].perlin_rate, 1.25);
    let back = Settings::from_toml_str(&s.to_toml_string().unwrap()).unwrap();
    assert_eq!(back.mappings[0].perlin_rate, 1.25);
}

#[test]
fn old_default_window_size_migrates_to_the_wider_default() {
    let s = Settings::from_toml_str("config_version = 2\n[gui]\nsize = [376.0, 852.0]\n").unwrap();
    assert_eq!(s.gui.size, Some([564.0, 852.0]));
    let s = Settings::from_toml_str("config_version = 2\n[gui]\nsize = [500.0, 700.0]\n").unwrap();
    assert_eq!(s.gui.size, Some([500.0, 700.0]));
}

#[test]
fn show_settings_on_bg_click_and_show_taskbar_icon_default_true_and_round_trip() {
    // Missing keys fall back to true.
    let s: Settings = toml::from_str("probability = 0.2\n").unwrap();
    assert!(s.show_settings_on_bg_click);
    assert!(s.show_taskbar_icon);
    let defaults = Settings::default();
    assert!(defaults.show_settings_on_bg_click);
    assert!(defaults.show_taskbar_icon);

    // Explicit false round-trips.
    let s: Settings = toml::from_str(
        "show_settings_on_bg_click = false\nshow_taskbar_icon = false\n",
    )
    .unwrap();
    assert!(!s.show_settings_on_bg_click);
    assert!(!s.show_taskbar_icon);
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert!(!back.show_settings_on_bg_click);
    assert!(!back.show_taskbar_icon);
}

#[test]
fn sinusoidal_parameters_round_trip_and_default() {
    let s = Settings::from_toml_str("mapping = \"sinusoidal\"\n").unwrap();
    assert_eq!(s.mappings[0].mapping, Mapping::Sinusoidal);
    assert_eq!(s.mappings[0].sinusoidal_amplitude, 0.25);
    assert_eq!(s.mappings[0].sinusoidal_scale, 1.0);
    assert_eq!(s.mappings[0].sinusoidal_angle, 0.0);

    let s = Settings::from_toml_str("mapping = \"sinusoidal-angle\"\n").unwrap();
    assert_eq!(s.mappings[0].mapping, Mapping::SinusoidalAngle);
    assert_eq!(s.mappings[0].sinusoidal_angle, 0.0);

    let mut s = Settings::default();
    s.mappings[0] = MappingSpec {
        mapping: Mapping::Sinusoidal,
        sinusoidal_amplitude: -0.2,
        sinusoidal_scale: 2.5,
        sinusoidal_angle: 135.0,
        ..MappingSpec::default()
    };
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(
        (
            back.mappings[0].sinusoidal_amplitude,
            back.mappings[0].sinusoidal_scale,
            back.mappings[0].sinusoidal_angle
        ),
        (-0.2, 2.5, 135.0)
    );
}

#[test]
fn sinusoidal_amplitude_is_limited_to_a_quarter() {
    // Loading (legacy or new config) clamps the sinusoidal amplitude to ±0.25.
    let s = Settings::from_toml_str("sinusoidal_amplitude = 0.5\n").unwrap();
    assert_eq!(s.mappings[0].sinusoidal_amplitude, 0.25);
    let s = Settings::from_toml_str("sinusoidal_amplitude = -0.9\n").unwrap();
    assert_eq!(s.mappings[0].sinusoidal_amplitude, -0.25);
    // to_config clamps as well.
    let mut s = Settings::default();
    s.mappings[0].sinusoidal_amplitude = 0.9;
    assert_eq!(
        s.to_config().unwrap().mappings.as_slice()[0].sinusoidal_amplitude,
        0.25
    );
    s.mappings[0].sinusoidal_amplitude = -0.9;
    assert_eq!(
        s.to_config().unwrap().mappings.as_slice()[0].sinusoidal_amplitude,
        -0.25
    );
}

#[test]
fn sinusoidal_cycle_is_per_mapping_and_limited() {
    assert_eq!(MappingSpec::default().sinusoidal_cycle, 0.0);
    // Legacy top-level sinusoidal_cycle migrates onto sinusoidal mappings.
    let s = Settings::from_toml_str("mapping = \"sinusoidal\"\nsinusoidal_cycle = 0.5\n").unwrap();
    assert_eq!(s.mappings.len(), 1);
    assert_eq!(s.mappings[0].sinusoidal_cycle, 0.5);
    // Clamping on load.
    let s = Settings::from_toml_str("mapping = \"sinusoidal\"\nsinusoidal_cycle = 99.0\n").unwrap();
    assert_eq!(s.mappings[0].sinusoidal_cycle, MAX_SINUSOIDAL_CYCLE);
    let s = Settings::from_toml_str("mapping = \"sinusoidal\"\nsinusoidal_cycle = -99.0\n").unwrap();
    assert_eq!(s.mappings[0].sinusoidal_cycle, MIN_SINUSOIDAL_CYCLE);
    // A new [[mappings]] entry can set its own cycle.
    let s = Settings::from_toml_str(
        "[[mappings]]\nmapping = \"sinusoidal\"\nsinusoidal_cycle = 0.5\n[[mappings]]\nmapping = \"sinusoidal-angle\"\nsinusoidal_cycle = -1.5\n",
    )
    .unwrap();
    assert_eq!(s.mappings.len(), 2);
    assert_eq!(s.mappings[0].sinusoidal_cycle, 0.5);
    assert_eq!(s.mappings[1].sinusoidal_cycle, -1.5);
    // Serializing for the GUI clamps too.
    let mut s = Settings::default();
    s.mappings[0] = MappingSpec {
        mapping: Mapping::Sinusoidal,
        sinusoidal_cycle: 7.0,
        ..MappingSpec::default()
    };
    let back = Settings::from_toml_str(&s.to_toml_string().unwrap()).unwrap();
    assert_eq!(back.mappings[0].sinusoidal_cycle, MAX_SINUSOIDAL_CYCLE);
}

#[test]
fn perlin_parameters_round_trip_and_default() {
    let s = Settings::from_toml_str("mapping = \"perlin-displacement\"\n").unwrap();
    assert_eq!(s.mappings[0].mapping, Mapping::PerlinDisplacement);
    assert_eq!(s.mappings[0].perlin_octaves, 4);
    assert_eq!(s.mappings[0].perlin_amplitude, 0.5);
    assert_eq!(s.mappings[0].perlin_scale, 1.0);

    let mut s = Settings::default();
    s.mappings[0] = MappingSpec {
        mapping: Mapping::PerlinDisplacement,
        perlin_octaves: 6,
        perlin_amplitude: 0.4,
        perlin_scale: 3.5,
        ..MappingSpec::default()
    };
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(back.mappings[0].mapping, Mapping::PerlinDisplacement);
    assert_eq!(
        (
            back.mappings[0].perlin_octaves,
            back.mappings[0].perlin_amplitude,
            back.mappings[0].perlin_scale
        ),
        (6, 0.4, 3.5)
    );
}

#[test]
fn perlin_amplitude_clamps_to_zero_to_one() {
    let mut spec = MappingSpec::new(Mapping::PerlinDisplacement);
    assert_eq!(spec.perlin_amplitude, 0.5);
    spec.perlin_amplitude = -0.4;
    spec.clamp();
    assert_eq!(spec.perlin_amplitude, 0.0);
    spec.perlin_amplitude = 1.5;
    spec.clamp();
    assert_eq!(spec.perlin_amplitude, 1.0);
    assert_eq!(crate::truchet::config::MIN_PERLIN_AMPLITUDE, 0.0);
    assert_eq!(crate::truchet::config::MAX_PERLIN_AMPLITUDE, 1.0);
}

#[test]
fn multiple_mappings_round_trip_in_order() {
    let text = r#"
[[mappings]]
mapping = "hyperbolic"
gravity_radius = 0.35

[[mappings]]
mapping = "perlin-displacement"
perlin_octaves = 6
perlin_amplitude = 0.4
perlin_scale = 2.0

[[mappings]]
mapping = "sinusoidal"
sinusoidal_amplitude = 0.2
sinusoidal_scale = 1.5
"#;
    let s = Settings::from_toml_str(text).unwrap();
    assert_eq!(s.mappings.len(), 3);
    assert_eq!(s.mappings[0].mapping, Mapping::Hyperbolic);
    assert_eq!(s.mappings[0].gravity_radius, 0.35);
    assert_eq!(s.mappings[1].mapping, Mapping::PerlinDisplacement);
    assert_eq!(s.mappings[1].perlin_octaves, 6);
    assert_eq!(s.mappings[1].perlin_amplitude, 0.4);
    assert_eq!(s.mappings[1].perlin_scale, 2.0);
    assert_eq!(s.mappings[2].mapping, Mapping::Sinusoidal);
    assert_eq!(s.mappings[2].sinusoidal_amplitude, 0.2);
    assert_eq!(s.mappings[2].sinusoidal_scale, 1.5);

    let serialized = s.to_toml_string().unwrap();
    assert!(serialized.contains("[[mappings]]"), "expected array of tables:\n{serialized}");
    let back = Settings::from_toml_str(&serialized).unwrap();
    assert_eq!(back.mappings, s.mappings);
    let cfg = back.to_config().unwrap();
    assert_eq!(cfg.mappings.len(), 3);
    assert_eq!(cfg.mappings.as_slice(), s.mappings.as_slice());
}

#[test]
fn legacy_flat_mapping_keys_migrate_to_one_mapping() {
    let text = r#"
theme = "nord-dark"
mapping = "gravity"
gravity_radius = 0.35
gravity_depth = 5.5
gravity_swirl = -0.8
hyperbolic_scale = 2.0
spin_rate = 0.2
zoom_amplitude = 1.8
zoom_rate = 0.25
sinusoidal_amplitude = 0.2
sinusoidal_scale = 2.5
sinusoidal_angle = 135.0
perlin_octaves = 6
perlin_amplitude = 0.4
perlin_scale = 3.5
config_version = 1
"#;
    let s = Settings::from_toml_str(text).unwrap();
    assert_eq!(s.config_version, Settings::CURRENT_VERSION);
    assert_eq!(s.mappings.len(), 1);
    let spec = s.mappings[0];
    assert_eq!(spec.mapping, Mapping::Gravity);
    assert_eq!(spec.gravity_radius, 0.35);
    assert_eq!(spec.gravity_depth, 5.5);
    assert_eq!(spec.gravity_swirl, -0.8);
    assert_eq!(spec.hyperbolic_scale, 2.0);
    assert_eq!(spec.spin_rate, 0.2);
    assert_eq!(spec.zoom_amplitude, 1.8);
    assert_eq!(spec.zoom_rate, 0.25);
    assert_eq!(spec.sinusoidal_amplitude, 0.2);
    assert_eq!(spec.sinusoidal_scale, 2.5);
    assert_eq!(spec.sinusoidal_angle, 135.0);
    assert_eq!(spec.perlin_octaves, 6);
    assert_eq!(spec.perlin_amplitude, 0.4);
    assert_eq!(spec.perlin_scale, 3.5);

    let serialized = s.to_toml_string().unwrap();
    assert!(serialized.contains("[[mappings]]"), "{serialized}");
    // The legacy keys are only written inside the [[mappings]] table.
    assert_eq!(serialized.matches("gravity_radius = 0.35").count(), 1, "{serialized}");
    let back = Settings::from_toml_str(&serialized).unwrap();
    assert_eq!(back.mappings, s.mappings);
}

#[test]
fn too_many_mappings_are_rejected_by_to_config() {
    let mut s = Settings::default();
    s.mappings = vec![MappingSpec::default(); MAX_MAPPINGS + 1];
    let err = s.to_config().unwrap_err();
    assert!(err.contains("at most"), "unexpected error: {err}");
}

#[test]
fn animation_rates_are_limited_to_50_per_second() {
    assert_eq!(MAX_ANIMATION_RATE, 50);
    // Deserialized configs clamp all three rates.
    let s = Settings::from_toml_str(
        "rotation_rate = 51\nresorption_rate = 999\nmutation_rate = 50\n",
    )
    .unwrap();
    assert_eq!(s.rotation_rate, 50);
    assert_eq!(s.resorption_rate, 50);
    assert_eq!(s.mutation_rate, 50);

    // Serializing for the GUI also clamps.
    let mut s = Settings::default();
    s.rotation_rate = 100;
    s.resorption_rate = 51;
    s.mutation_rate = 52;
    let text = s.to_toml_string().unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(
        (back.rotation_rate, back.resorption_rate, back.mutation_rate),
        (50, 50, 50)
    );
    s.clamp_rates();
    assert_eq!(
        (s.rotation_rate, s.resorption_rate, s.mutation_rate),
        (50, 50, 50)
    );
}

#[test]
fn old_position_fields_are_ignored_gracefully() {
    let s: Settings =
        toml::from_str("[gui]\nlast_output = \"DP-1\"\n\n[gui.positions]\nDP-1 = [1.0, 2.0]\n")
            .unwrap();
    assert_eq!(s.gui.last_output.as_deref(), Some("DP-1"));
    assert_eq!(s.gui.size, Some([564.0, 852.0]));
}

/// The mutation_* keys mean tile-shape replacement again; they are
/// independent of the resorption_* fields.
#[test]
fn mutation_keys_map_to_tile_shape_mutation() {
    let s: Settings = toml::from_str(
        "resorption_rate = 3\nresorption_type = \"continuous\"\nmutation_rate = 7\nmutation_type = \"batch\"\n",
    )
    .unwrap();
    assert_eq!(s.resorption_rate, 3);
    assert_eq!(s.resorption_type, "continuous");
    assert_eq!(s.mutation_rate, 7);
    assert_eq!(s.mutation_type, "batch");

    // Defaults: all three animations run continuously at 5/3/5 ops/s.
    let s = Settings::default();
    assert_eq!(s.rotation_rate, 5);
    assert_eq!(s.resorption_rate, 3);
    assert_eq!(s.mutation_rate, 5);
    assert_eq!(s.rotation_type, "continuous");
    assert_eq!(s.resorption_type, "continuous");
    assert_eq!(s.mutation_type, "continuous");
}

#[test]
fn motif_groups_cover_every_motif_once() {
    let mut seen: Vec<usize> = motif_display_order();
    seen.sort_unstable();
    assert_eq!(seen, (0..CARLSON_MOTIF_NAMES.len()).collect::<Vec<_>>());
    // Related tiles share a group.
    for group in CARLSON_MOTIF_GROUPS {
        let names: Vec<&str> = group.iter().map(|&i| CARLSON_MOTIF_NAMES[i]).collect();
        assert!(
            names.iter().all(|n| n.starts_with('f'))
                || names.iter().all(|n| n.starts_with('t'))
                || names.iter().all(|n| *n == "/" || *n == "\\")
                || names.iter().all(|n| *n == "-" || *n == "|")
                || names.iter().all(|n| ["+.", "+", "x."].contains(n))
                || names.iter().all(|n| *n == BLANK_MOTIF_NAME),
            "mixed family in group {names:?}"
        );
    }
}

#[test]
fn blank_motif_migration_only_applies_to_old_configs() {
    // Defaults: `+` and `+!` are excluded and the blank `0` motif is enabled;
    // Config agrees.
    let s = Settings::default();
    assert_eq!(s.exclude, vec!["+".to_string(), "+!".to_string()]);
    assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);
    assert_eq!(s.to_config().unwrap().excluded_inverse, 1u16 << 9);
    assert_eq!(Config::default().excluded, 1u16 << 9);
    assert_eq!(Config::default().excluded_inverse, 1u16 << 9);

    // An old config file (no config_version) that didn't know about "0" gets
    // it excluded so the blank motif stays disabled there; version 6 adds the
    // inverse names for the old family-level exclusions.
    let s = Settings::from_toml_str("exclude = [\"+\"]\n").unwrap();
    assert_eq!(s.config_version, Settings::CURRENT_VERSION);
    assert_eq!(
        s.exclude,
        vec![
            "+".to_string(),
            BLANK_MOTIF_NAME.to_string(),
            "+!".to_string(),
            format!("{BLANK_MOTIF_NAME}!")
        ]
    );
    assert_eq!(
        s.to_config().unwrap().excluded,
        (1u16 << 9) | BLANK_MOTIF_BIT
    );
    assert_eq!(
        s.to_config().unwrap().excluded_inverse,
        (1u16 << 9) | BLANK_MOTIF_BIT
    );

    // A versioned config with only "+" excluded keeps the blank motif enabled,
    // and gets "+!" added by the version-6 migration.
    let s = Settings::from_toml_str("config_version = 1\nexclude = [\"+\"]\n").unwrap();
    assert_eq!(s.exclude, vec!["+".to_string(), "+!".to_string()]);
    assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);
    assert_eq!(s.to_config().unwrap().excluded_inverse, 1u16 << 9);

    // A version-6 config keeps regular and inverse exclusions separate.
    let s = Settings::from_toml_str(
        "config_version = 6\nexclude = [\"+\"]\n",
    )
    .unwrap();
    assert_eq!(s.exclude, vec!["+".to_string()]);
    assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);
    assert_eq!(s.to_config().unwrap().excluded_inverse, 0);
}

#[test]
fn durations_parse() {
    assert_eq!(parse_duration_secs("30s").unwrap(), 30.0);
    assert_eq!(parse_duration_secs("500ms").unwrap(), 0.5);
    assert_eq!(parse_duration_secs("2m").unwrap(), 120.0);
    assert_eq!(parse_duration_secs("12").unwrap(), 12.0);
    assert!(parse_duration_secs("30x").is_err());
    assert!(parse_duration_secs("abc").is_err());
}

#[test]
fn to_config_resolves_theme_and_exclude() {
    let mut s = Settings::default();
    s.theme = Some("nord-dark".into());
    s.exclude = vec!["+".into()];
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.excluded, 1u16 << 9); // "+"
    let (fg, bg) = s.resolve_colors().unwrap();
    assert_eq!((fg, bg), (0xFF2E3440, 0xFF3B4252));
}

#[test]
fn tiling_defaults_round_trips_and_migrates() {
    // Missing key defaults to square Carlson-Smith.
    let s: Settings = toml::from_str("theme = \"nord-dark\"\n").unwrap();
    assert_eq!(s.tiling, Tiling::CarlsonSmith);
    let migrated = Settings::from_toml_str("config_version = 4\ntiling = \"hexagonal-carlson-smith\"\n").unwrap();
    assert_eq!(migrated.config_version, Settings::CURRENT_VERSION);
    assert_eq!(migrated.tiling, Tiling::HexagonalCarlsonSmith);
    assert_eq!(migrated.to_config().unwrap().tiling, Tiling::HexagonalCarlsonSmith);

    let mut s = Settings::default();
    s.tiling = Tiling::HexagonalCarlsonSmith;
    let text = s.to_toml_string().unwrap();
    assert!(text.contains("tiling = \"hexagonal-carlson-smith\""), "{text}");
    let back = Settings::from_toml_str(&text).unwrap();
    assert_eq!(back.tiling, Tiling::HexagonalCarlsonSmith);

    // Unknown values are rejected by serde instead of silently changing tiling.
    assert!(Settings::from_toml_str("tiling = \"unknown\"\n").is_err());
}

#[test]
fn outline_hex_tiles_round_trips_and_reaches_config() {
    let mut s = Settings::default();
    assert!(!s.outline_hex_tiles);
    s.tiling = Tiling::HexagonalCarlsonSmith;
    s.outline_hex_tiles = true;
    let text = s.to_toml_string().unwrap();
    assert!(text.contains("outline_hex_tiles = true"), "{text}");
    let back = Settings::from_toml_str(&text).unwrap();
    assert!(back.outline_hex_tiles);
    assert!(back.to_config().unwrap().outline_hex_tiles);
    let missing: Settings = toml::from_str("").unwrap();
    assert!(!missing.outline_hex_tiles);
}

#[test]
fn disabled_mappings_are_ignored_in_effective_config_but_settings_are_kept() {
    let mut s = Settings::default();
    s.mappings = vec![
        MappingSpec {
            mapping: Mapping::Hyperbolic,
            hyperbolic_scale: 2.0,
            enabled: true,
            ..MappingSpec::default()
        },
        MappingSpec {
            mapping: Mapping::Sinusoidal,
            sinusoidal_amplitude: 0.2,
            enabled: false,
            ..MappingSpec::default()
        },
    ];
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.mappings.len(), 1);
    assert_eq!(cfg.mappings.as_slice()[0].mapping, Mapping::Hyperbolic);
    assert_eq!(cfg.mappings.as_slice()[0].hyperbolic_scale, 2.0);

    // Disabled settings survive TOML round-trip untouched.
    let text = s.to_toml_string().unwrap();
    assert!(text.contains("enabled = false"), "{text}");
    let back = Settings::from_toml_str(&text).unwrap();
    assert_eq!(back.mappings, s.mappings);
    assert!(!back.mappings[1].enabled);
    assert_eq!(back.mappings[1].sinusoidal_amplitude, 0.2);

    // Disabling the first and enabling the second uses only the second.
    s.mappings[0].enabled = false;
    s.mappings[1].enabled = true;
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.mappings.len(), 1);
    assert_eq!(cfg.mappings.as_slice()[0].mapping, Mapping::Sinusoidal);

    // All disabled: fall back to one default Linear mapping.
    s.mappings[1].enabled = false;
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.mappings.len(), 1);
    assert_eq!(cfg.mappings.as_slice()[0].mapping, Mapping::Linear);
    assert_eq!(cfg.mappings.as_slice()[0], MappingSpec::default());

    // Old mapping tables without `enabled` default to enabled.
    let old = Settings::from_toml_str("[[mappings]]\nmapping = \"spin\"\n").unwrap();
    assert!(old.mappings[0].enabled);
    assert_eq!(
        old.to_config().unwrap().mappings.as_slice()[0].mapping,
        Mapping::Spin
    );
}

#[test]
fn hex_exclude_round_trips_and_filters_hex_motifs() {
    use crate::settings::{
        hex_motif_index, ALL_HEX_MOTIFS_MASK, HEX_MOTIF_NAMES,
    };
    use truchet::Config as TruchetConfig;
    use truchet::Pattern;

    let mut s = Settings::default();
    assert!(s.hex_exclude.is_empty());
    assert_eq!(s.to_config().unwrap().hex_excluded, 0);

    s.tiling = Tiling::HexagonalCarlsonSmith;
    s.hex_exclude = vec![
        "hex-longdiv".to_string(),
        "diamond-joinall!".to_string(),
    ];
    let cfg = s.to_config().unwrap();
    assert_eq!(
        cfg.hex_excluded,
        1u16 << hex_motif_index("hex-longdiv").unwrap()
    );
    assert_eq!(
        cfg.hex_excluded_inverse,
        1u16 << hex_motif_index("diamond-joinall").unwrap()
    );
    let text = s.to_toml_string().unwrap();
    assert!(text.contains("hex_exclude"), "{text}");
    let back = Settings::from_toml_str(&text).unwrap();
    assert_eq!(back.hex_exclude, s.hex_exclude);

    // Unknown names and excluding every hex motif are rejected.
    s.hex_exclude = vec!["not-a-hex-motif".into()];
    assert!(s.to_config().is_err());
    s.hex_exclude = HEX_MOTIF_NAMES.iter().map(|n| n.to_string()).collect();
    assert_eq!(s.to_config().unwrap_err(), "cannot exclude all hex tile motifs");
    s.hex_exclude = HEX_MOTIF_NAMES.iter().map(|n| format!("{n}!")).collect();
    assert_eq!(
        s.to_config().unwrap_err(),
        "cannot exclude all inverted hex tile motifs"
    );
    let _ = ALL_HEX_MOTIFS_MASK;

    // Engine filtering: exclude hex-foureyes (index 3) from top-level hex cells.
    let cfg = TruchetConfig {
        base: 64,
        passes: 0,
        probability: 0.0,
        excluded: 0,
        hex_excluded: 1u16 << hex_motif_index("hex-foureyes").unwrap(),
        tiling: Tiling::HexagonalCarlsonSmith,
        ..TruchetConfig::default()
    };
    let pattern = Pattern::with_seed(
        320,
        240,
        cfg,
        truchet::rng::stable_seed(320, 240),
    );
    assert!(pattern.hex_tile_instances().iter().all(|t| t.design != 3));

    // Old configs without hex_exclude default to no hex exclusions.
    let missing: Settings = toml::from_str("theme = \"nord-dark\"\n").unwrap();
    assert!(missing.hex_exclude.is_empty());
}

#[test]
fn square_regular_and_inverse_exclusions_are_separate() {
    use crate::settings::CARLSON_MOTIF_NAMES;
    let mut s = Settings::default();
    s.exclude = vec!["+".to_string(), "-!".to_string()];
    let cfg = s.to_config().unwrap();
    let plus = CARLSON_MOTIF_NAMES.iter().position(|&n| n == "+").unwrap();
    let minus = CARLSON_MOTIF_NAMES.iter().position(|&n| n == "-").unwrap();
    assert_eq!(cfg.excluded, 1u16 << plus);
    assert_eq!(cfg.excluded_inverse, 1u16 << minus);
    assert_eq!(s.to_config().unwrap().hex_excluded, 0);

    // Leading ! is accepted as an alias and normalised when toggled by the UI.
    s.exclude = vec!["!+".to_string()];
    let cfg = s.to_config().unwrap();
    assert_eq!(cfg.excluded, 0);
    assert_eq!(cfg.excluded_inverse, 1u16 << plus);

    // All regular or all inverse variants excluded is rejected.
    s.exclude = CARLSON_MOTIF_NAMES.iter().map(|n| n.to_string()).collect();
    assert_eq!(s.to_config().unwrap_err(), "cannot exclude all tile motifs");
    s.exclude = CARLSON_MOTIF_NAMES.iter().map(|n| format!("{n}!")).collect();
    assert_eq!(
        s.to_config().unwrap_err(),
        "cannot exclude all inverted tile motifs"
    );
}
