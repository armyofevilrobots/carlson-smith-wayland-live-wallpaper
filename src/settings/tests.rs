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
    assert_eq!(s.tile_size, 128);
    assert_eq!(s.subdivision_strategy, "none");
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
}

#[test]
fn gravity_parameters_round_trip_and_default() {
    let s: Settings = toml::from_str("mapping = \"gravity\"\n").unwrap();
    assert_eq!(s.mapping, Mapping::Gravity);
    assert_eq!(s.gravity_radius, 0.2);
    assert_eq!(s.gravity_depth, 3.0);
    assert_eq!(s.gravity_swirl, 1.2);

    let mut s = Settings::default();
    s.gravity_radius = 0.35;
    s.gravity_depth = 5.5;
    s.gravity_swirl = -0.8;
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(
        (back.gravity_radius, back.gravity_depth, back.gravity_swirl),
        (0.35, 5.5, -0.8)
    );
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
    let s: Settings = toml::from_str("mapping = \"sinusoidal\"\n").unwrap();
    assert_eq!(s.mapping, Mapping::Sinusoidal);
    assert_eq!(s.sinusoidal_amplitude, 0.5);
    assert_eq!(s.sinusoidal_scale, 1.0);
    assert_eq!(s.sinusoidal_angle, 0.0);

    let s: Settings = toml::from_str("mapping = \"sinusoidal-angle\"\n").unwrap();
    assert_eq!(s.mapping, Mapping::SinusoidalAngle);
    assert_eq!(s.sinusoidal_angle, 0.0);

    let mut s = Settings::default();
    s.sinusoidal_amplitude = -0.35;
    s.sinusoidal_scale = 2.5;
    s.sinusoidal_angle = 135.0;
    let text = toml::to_string_pretty(&s).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();
    assert_eq!(
        (
            back.sinusoidal_amplitude,
            back.sinusoidal_scale,
            back.sinusoidal_angle
        ),
        (-0.35, 2.5, 135.0)
    );
}

#[test]
fn old_position_fields_are_ignored_gracefully() {
    let s: Settings =
        toml::from_str("[gui]\nlast_output = \"DP-1\"\n\n[gui.positions]\nDP-1 = [1.0, 2.0]\n")
            .unwrap();
    assert_eq!(s.gui.last_output.as_deref(), Some("DP-1"));
    assert_eq!(s.gui.size, None);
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

    // Defaults: both animations off.
    let s = Settings::default();
    assert_eq!(s.resorption_rate, 0);
    assert_eq!(s.mutation_rate, 0);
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
fn blank_motif_is_excluded_by_default_and_migrated_into_old_configs() {
    // Defaults: only the blank `0` motif is excluded, and Config agrees.
    let s = Settings::default();
    assert_eq!(s.exclude, vec![BLANK_MOTIF_NAME.to_string()]);
    assert_eq!(s.to_config().unwrap().excluded, BLANK_MOTIF_BIT);
    assert_eq!(Config::default().excluded, BLANK_MOTIF_BIT);

    // An old config file (no config_version) that didn't know about "0" gets
    // it excluded so the new motif stays disabled.
    let s = Settings::from_toml_str("exclude = [\"+\"]\n").unwrap();
    assert_eq!(s.config_version, Settings::CURRENT_VERSION);
    assert_eq!(
        s.exclude,
        vec!["+".to_string(), BLANK_MOTIF_NAME.to_string()]
    );
    assert_eq!(
        s.to_config().unwrap().excluded,
        (1u16 << 9) | BLANK_MOTIF_BIT
    );

    // A versioned config that deliberately omits "0" enables it.
    let s = Settings::from_toml_str("config_version = 1\nexclude = [\"+\"]\n").unwrap();
    assert_eq!(s.exclude, vec!["+".to_string()]);
    assert_eq!(s.to_config().unwrap().excluded, 1u16 << 9);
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
