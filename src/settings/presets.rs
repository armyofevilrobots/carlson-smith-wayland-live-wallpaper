//! Named presets saved as `csw-preset-<name>.toml` in the config directory.
//!
//! A preset captures the state of the Theme, Tiling, Subdivision, Mapping,
//! Entropy and Exclude motifs sections. Applying a preset replaces only those fields and
//! leaves the Advanced and GUI/window settings untouched.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{config_dir, MappingSpec, Settings, Tiling};

/// Prefix of saved preset files (and forbidden prefix for preset names).
pub const PRESET_PREFIX: &str = "csw-preset-";
/// Extension of saved preset files.
pub const PRESET_EXTENSION: &str = "toml";
/// Maximum preset name length in bytes.
pub const MAX_PRESET_NAME_BYTES: usize = 200;

const PRESET_SUFFIX: &str = ".toml";

/// The saved state of the Theme, Subdivision, Mapping, Entropy and Exclude
/// motifs sections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    // Theme
    pub theme: Option<String>,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub follow_dux_theme: bool,
    // Tiling
    pub tiling: Tiling,
    // Subdivision
    pub subdivision_strategy: String,
    pub tri_mirror_radius: f64,
    pub probability: f64,
    pub tile_size: usize,
    pub passes: usize,
    // Entropy
    pub rotation_rate: usize,
    pub rotation_type: String,
    pub resorption_rate: usize,
    pub resorption_type: String,
    pub mutation_rate: usize,
    pub mutation_type: String,
    // Exclude motifs
    pub exclude: Vec<String>,
    pub hex_exclude: Vec<String>,
    // Mapping (kept last so TOML emits `[[mappings]]` at the end)
    pub mappings: Vec<MappingSpec>,
}

impl Default for Preset {
    fn default() -> Self {
        let s = Settings::default();
        Self {
            theme: s.theme,
            fg: s.fg,
            bg: s.bg,
            follow_dux_theme: s.follow_dux_theme,
            tiling: s.tiling,
            subdivision_strategy: s.subdivision_strategy,
            tri_mirror_radius: s.tri_mirror_radius,
            probability: s.probability,
            tile_size: s.tile_size,
            passes: s.passes,
            rotation_rate: s.rotation_rate,
            rotation_type: s.rotation_type,
            resorption_rate: s.resorption_rate,
            resorption_type: s.resorption_type,
            mutation_rate: s.mutation_rate,
            mutation_type: s.mutation_type,
            exclude: s.exclude,
            hex_exclude: s.hex_exclude,
            mappings: s.mappings,
        }
    }
}

impl Preset {
    /// Capture the Theme/Subdivision/Mapping/Entropy/Exclude sections from
    /// `settings`.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            theme: settings.theme.clone(),
            fg: settings.fg.clone(),
            bg: settings.bg.clone(),
            follow_dux_theme: settings.follow_dux_theme,
            tiling: settings.tiling,
            subdivision_strategy: settings.subdivision_strategy.clone(),
            tri_mirror_radius: settings.tri_mirror_radius,
            probability: settings.probability,
            tile_size: settings.tile_size,
            passes: settings.passes,
            rotation_rate: settings.rotation_rate,
            rotation_type: settings.rotation_type.clone(),
            resorption_rate: settings.resorption_rate,
            resorption_type: settings.resorption_type.clone(),
            mutation_rate: settings.mutation_rate,
            mutation_type: settings.mutation_type.clone(),
            exclude: settings.exclude.clone(),
            hex_exclude: settings.hex_exclude.clone(),
            mappings: settings.mappings.clone(),
        }
    }

    /// Replace the Theme/Subdivision/Mapping/Entropy/Exclude sections in
    /// `settings`, leaving Advanced and GUI/window settings untouched.
    pub fn apply_to(&self, settings: &mut Settings) {
        settings.theme = self.theme.clone();
        settings.fg = self.fg.clone();
        settings.bg = self.bg.clone();
        settings.follow_dux_theme = self.follow_dux_theme;
        settings.tiling = self.tiling;
        settings.subdivision_strategy = self.subdivision_strategy.clone();
        settings.tri_mirror_radius = self.tri_mirror_radius;
        settings.probability = self.probability;
        settings.tile_size = self.tile_size;
        settings.passes = self.passes;
        settings.rotation_rate = self.rotation_rate;
        settings.rotation_type = self.rotation_type.clone();
        settings.resorption_rate = self.resorption_rate;
        settings.resorption_type = self.resorption_type.clone();
        settings.mutation_rate = self.mutation_rate;
        settings.mutation_type = self.mutation_type.clone();
        settings.exclude = self.exclude.clone();
        settings.hex_exclude = self.hex_exclude.clone();
        settings.mappings = self.mappings.clone();

        // Keep values valid even for hand-edited preset files.
        settings.probability = settings.probability.clamp(0.0, 1.0);
        settings.tile_size = settings.tile_size.max(1);
        settings.clamp_values();
        if settings.mappings.is_empty() {
            settings.mappings.push(MappingSpec::default());
        }
    }
}

/// Validate a preset name. Leading/trailing whitespace is ignored.
///
/// A name is invalid if it is empty, starts with `csw-preset` (case
/// insensitively), is `.` or `..`, contains `/`, `\`, NUL or control
/// characters, or is longer than [`MAX_PRESET_NAME_BYTES`].
pub fn validate_preset_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("preset name cannot be empty".into());
    }
    if name.to_lowercase().starts_with("csw-preset") {
        return Err("preset name must not start with 'csw-preset'".into());
    }
    if name == "." || name == ".." {
        return Err("preset name cannot be '.' or '..'".into());
    }
    if name
        .chars()
        .any(|c| c == '/' || c == '\\' || c == '\0' || c.is_control())
    {
        return Err("preset name contains characters that cannot be used in a filename".into());
    }
    if name.len() > MAX_PRESET_NAME_BYTES {
        return Err(format!(
            "preset name is too long (maximum {MAX_PRESET_NAME_BYTES} bytes)"
        ));
    }
    Ok(())
}

/// File name for a preset: `csw-preset-<name>.toml`.
pub fn preset_file_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    validate_preset_name(name)?;
    Ok(format!("{PRESET_PREFIX}{name}.{PRESET_EXTENSION}"))
}

/// Path of a preset in the user's config directory.
pub fn preset_path(name: &str) -> Result<PathBuf, String> {
    let dir = config_dir().ok_or_else(|| "no config directory".to_string())?;
    preset_path_in(&dir, name)
}

/// Path of a preset inside `dir`.
pub fn preset_path_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(dir.join(preset_file_name(name)?))
}

/// Names of all readable preset files in the user's config directory.
pub fn list_preset_names() -> Result<Vec<String>, String> {
    let dir = config_dir().ok_or_else(|| "no config directory".to_string())?;
    list_preset_names_in(&dir)
}

/// Names of all preset files in `dir`, sorted alphabetically.
pub fn list_preset_names_in(dir: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("could not read {}: {e}", dir.display())),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("could not read {}: {e}", dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("could not inspect {}: {e}", entry.path().display()))?;
        if !file_type.is_file() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        let Some(rest) = file_name.strip_prefix(PRESET_PREFIX) else {
            continue;
        };
        let Some(name) = rest.strip_suffix(PRESET_SUFFIX) else {
            continue;
        };
        if validate_preset_name(name).is_ok() {
            names.push(name.to_string());
        }
    }
    names.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    Ok(names)
}

/// Load a preset from the user's config directory.
pub fn load_preset(name: &str) -> Result<Preset, String> {
    let dir = config_dir().ok_or_else(|| "no config directory".to_string())?;
    load_preset_in(&dir, name)
}

/// Load a preset from `dir`.
pub fn load_preset_in(dir: &Path, name: &str) -> Result<Preset, String> {
    let path = preset_path_in(dir, name)?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    toml::from_str::<Preset>(&text)
        .map_err(|e| format!("could not parse {}: {e}", path.display()))
}

/// Save the current preset sections from `settings` into
/// `<config_dir>/csw-preset-<name>.toml` (atomically).
pub fn save_preset(name: &str, settings: &Settings) -> Result<PathBuf, String> {
    let dir = config_dir().ok_or_else(|| "no config directory".to_string())?;
    save_preset_in(&dir, name, settings)
}

/// Save the current preset sections from `settings` into
/// `<dir>/csw-preset-<name>.toml` (atomically).
pub fn save_preset_in(dir: &Path, name: &str, settings: &Settings) -> Result<PathBuf, String> {
    let path = preset_path_in(dir, name)?;
    let preset = Preset::from_settings(settings);
    let text = toml::to_string_pretty(&preset)
        .map_err(|e| format!("could not serialize preset: {e}"))?;
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| "invalid preset path".to_string())?
        .to_string_lossy();
    let tmp = dir.join(format!(".{file_name}.tmp"));
    std::fs::write(&tmp, text)
        .map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| format!("could not save {}: {e}", path.display()))?;
    Ok(path)
}

/// Delete a preset's TOML file from the user's config directory.
pub fn delete_preset(name: &str) -> Result<PathBuf, String> {
    let dir = config_dir().ok_or_else(|| "no config directory".to_string())?;
    delete_preset_in(&dir, name)
}

/// Delete a preset's TOML file from `dir`.
pub fn delete_preset_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = preset_path_in(dir, name)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(e) => Err(format!("could not delete {}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Mapping;

    #[test]
    fn preset_name_validation() {
        for ok in ["foo", "My Preset", "dark_1", "a.b", "Café"] {
            assert!(validate_preset_name(ok).is_ok(), "{ok} should be valid");
        }
        let long = "x".repeat(MAX_PRESET_NAME_BYTES + 1);
        for bad in [
            "",
            "   ",
            "csw-preset",
            "csw-preset-test",
            "CSW-PRESET-test",
            "a/b",
            "a\\b",
            ".",
            "..",
            "bad\nname",
            long.as_str(),
        ] {
            assert!(
                validate_preset_name(bad).is_err(),
                "{bad:?} should be invalid"
            );
        }
    }

    #[test]
    fn preset_file_name_and_path() {
        assert_eq!(preset_file_name("foo").unwrap(), "csw-preset-foo.toml");
        assert_eq!(
            preset_file_name(" My Preset ").unwrap(),
            "csw-preset-My Preset.toml"
        );
        assert!(preset_file_name("csw-preset-x").is_err());
        let path = preset_path_in(Path::new("/tmp/csw"), "foo").unwrap();
        assert_eq!(path, PathBuf::from("/tmp/csw/csw-preset-foo.toml"));
    }

    #[test]
    fn preset_round_trip_captures_only_preset_sections() {
        let mut source = Settings::default();
        source.theme = Some("gruvbox-dark".into());
        source.fg = Some("#112233".into());
        source.bg = Some("#445566".into());
        source.follow_dux_theme = true;
        source.tiling = Tiling::HexagonalCarlsonSmith;
        source.subdivision_strategy = "tri-mirror-radius".into();
        source.tri_mirror_radius = 2.5;
        source.probability = 0.42;
        source.tile_size = 96;
        source.passes = 2;
        source.rotation_rate = 11;
        source.rotation_type = "batch".into();
        source.resorption_rate = 7;
        source.resorption_type = "continuous".into();
        source.mutation_rate = 4;
        source.mutation_type = "batch".into();
        source.exclude = vec!["+".into(), "0".into()];
        source.hex_exclude = vec!["hex-shortdiv".into(), "tri-threedots".into()];
        source.mappings = vec![
            MappingSpec {
                mapping: Mapping::Hyperbolic,
                hyperbolic_scale: 2.0,
                ..MappingSpec::default()
            },
            MappingSpec {
                mapping: Mapping::Spin,
                spin_rate: 0.1,
                enabled: false,
                ..MappingSpec::default()
            },
        ];
        // Advanced/GUI fields should NOT be captured.
        source.debug_tiles = true;
        source.outline_hex_tiles = true;
        source.retry_callback_delay = 12.0;
        source.show_settings_on_bg_click = false;
        source.show_taskbar_icon = false;
        source.gui.size = Some([600.0, 700.0]);
        source.accordions.insert("presets".into(), true);

        let preset = Preset::from_settings(&source);
        let text = toml::to_string_pretty(&preset).unwrap();
        let back: Preset = toml::from_str(&text).unwrap();
        assert_eq!(back, preset);

        let mut target = Settings::default();
        target.debug_tiles = false;
        target.retry_callback_delay = 30.0;
        target.show_settings_on_bg_click = true;
        target.show_taskbar_icon = true;
        target.gui.size = Some([376.0, 852.0]);
        target.accordions.insert("appearance".into(), true);
        back.apply_to(&mut target);

        assert_eq!(target.theme.as_deref(), Some("gruvbox-dark"));
        assert_eq!(target.fg.as_deref(), Some("#112233"));
        assert_eq!(target.bg.as_deref(), Some("#445566"));
        assert!(target.follow_dux_theme);
        assert_eq!(target.tiling, Tiling::HexagonalCarlsonSmith);
        assert_eq!(target.subdivision_strategy, "tri-mirror-radius");
        assert_eq!(target.tri_mirror_radius, 2.5);
        assert_eq!(target.probability, 0.42);
        assert_eq!(target.tile_size, 96);
        assert_eq!(target.passes, 2);
        assert_eq!(target.rotation_rate, 11);
        assert_eq!(target.rotation_type, "batch");
        assert_eq!(target.resorption_rate, 7);
        assert_eq!(target.mutation_rate, 4);
        assert_eq!(target.exclude, vec!["+", "0"]);
        assert_eq!(target.hex_exclude, vec!["hex-shortdiv", "tri-threedots"]);
        assert_eq!(target.mappings.len(), 2);
        assert_eq!(target.mappings[0].hyperbolic_scale, 2.0);
        assert_eq!(target.mappings[1].spin_rate, 0.1);
        assert!(!target.mappings[1].enabled, "disabled mapping state must be part of a preset");

        // Non-preset fields are untouched.
        assert!(!target.debug_tiles);
        assert!(!target.outline_hex_tiles);
        assert_eq!(target.retry_callback_delay, 30.0);
        assert!(target.show_settings_on_bg_click);
        assert!(target.show_taskbar_icon);
        assert_eq!(target.gui.size, Some([376.0, 852.0]));
        assert_eq!(target.accordions.get("appearance"), Some(&true));
        assert_eq!(target.accordions.get("presets"), None);
    }

    #[test]
    fn preset_files_are_listed_loaded_and_overwritten() {
        let dir = std::env::temp_dir().join(format!("csw-preset-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Stray files and invalid preset names are ignored.
        std::fs::write(dir.join("config.toml"), "theme = \"nord-dark\"\n").unwrap();
        std::fs::write(dir.join("not-a-preset.toml"), "").unwrap();
        std::fs::write(dir.join("csw-preset-csw-preset-x.toml"), "").unwrap();

        let mut s = Settings::default();
        s.tile_size = 123;
        let path = save_preset_in(&dir, "zeta", &s).unwrap();
        assert_eq!(path, dir.join("csw-preset-zeta.toml"));
        assert!(path.exists());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("tile_size = 123"), "unexpected preset:\n{text}");
        assert!(!text.contains("retry_callback_delay"));
        assert!(!text.contains("debug_tiles"));

        s.tile_size = 77;
        save_preset_in(&dir, "alpha", &s).unwrap();
        let names = list_preset_names_in(&dir).unwrap();
        assert_eq!(names, vec!["alpha".to_string(), "zeta".to_string()]);
        let loaded = load_preset_in(&dir, "zeta").unwrap();
        assert_eq!(loaded.tile_size, 123);

        // Saving the same name overwrites the preset.
        s.tile_size = 55;
        save_preset_in(&dir, "zeta", &s).unwrap();
        let loaded = load_preset_in(&dir, "zeta").unwrap();
        assert_eq!(loaded.tile_size, 55);
        let names = list_preset_names_in(&dir).unwrap();
        assert_eq!(names, vec!["alpha".to_string(), "zeta".to_string()]);

        // Deleting removes the preset file and its entry from the list.
        let deleted = delete_preset_in(&dir, "alpha").unwrap();
        assert_eq!(deleted, dir.join("csw-preset-alpha.toml"));
        assert!(!deleted.exists());
        assert_eq!(list_preset_names_in(&dir).unwrap(), vec!["zeta".to_string()]);
        // Deleting a missing preset is a no-op; invalid names are rejected.
        assert!(delete_preset_in(&dir, "alpha").is_ok());
        assert!(delete_preset_in(&dir, "csw-preset-x").is_err());
        // The overwritten preset is still intact.
        assert_eq!(load_preset_in(&dir, "zeta").unwrap().tile_size, 55);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_preset_files_use_defaults() {
        let preset: Preset = toml::from_str("theme = \"gruvbox-dark\"\n").unwrap();
        assert_eq!(preset.theme.as_deref(), Some("gruvbox-dark"));
        assert_eq!(preset.tiling, Tiling::CarlsonSmith);
        assert!(preset.hex_exclude.is_empty());
        assert_eq!(preset.tri_mirror_radius, 4.0);
        assert_eq!(preset.tile_size, 180);
        assert_eq!(preset.probability, 0.9);
        assert_eq!(preset.mappings, vec![MappingSpec::default()]);
    }

    #[test]
    fn preset_clamps_values_on_apply() {
        let preset = Preset {
            rotation_rate: 999,
            probability: 2.0,
            tile_size: 0,
            mappings: vec![MappingSpec {
                mapping: Mapping::Sinusoidal,
                sinusoidal_amplitude: 0.9,
                ..MappingSpec::default()
            }],
            ..Preset::default()
        };
        assert!(preset.mappings[0].sinusoidal_amplitude > 0.25);
        let mut s = Settings::default();
        preset.apply_to(&mut s);
        assert_eq!(s.rotation_rate, 50);
        assert_eq!(s.probability, 1.0);
        assert!(s.tile_size >= 1);
        assert_eq!(s.mappings[0].sinusoidal_amplitude, 0.25);
    }
}
