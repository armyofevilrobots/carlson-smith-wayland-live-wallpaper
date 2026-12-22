//! Follow the theme currently set in DMS/Dux.
//!
//! Reads `~/.config/dms/settings.json` (`customThemeFile` +
//! `registryThemeVariants`) to work out the active theme, maps it onto one of
//! our `--theme` names, and watches the file with inotify so changes apply
//! live. Unmatched themes fall back to the entry whose registry palette is
//! nearest in RGB.

use std::ffi::CString;
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;

use serde_json::Value;

use carlson_wallpaper::settings::theme::theme_from_name;
use carlson_wallpaper::settings::theme_palette::REGISTRY_PALETTES;

/// `$HOME/.config/dms` (honours `XDG_CONFIG_HOME` would be wrong here: DMS uses
/// `~/.config/dms`).
pub fn dms_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config").join("dms"))
}

fn settings_json_path() -> Option<PathBuf> {
    dms_dir().map(|d| d.join("settings.json"))
}

// ---- theme resolution -----------------------------------------------------

fn kebab(s: &str) -> String {
    // camelCase / snake_case -> kebab-case ("rosePine" -> "rose-pine").
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('-') {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else if c == '_' || c == ' ' {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_mode(s: &str) -> String {
    s.trim_end_matches("-dark").trim_end_matches("-light").to_string()
}

fn is_known(name: &str) -> bool {
    theme_from_name(name).is_some()
}

fn hex_rgb(s: &str) -> Option<(f64, f64, f64)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    Some((
        u8::from_str_radix(&h[0..2], 16).ok()? as f64,
        u8::from_str_radix(&h[2..4], 16).ok()? as f64,
        u8::from_str_radix(&h[4..6], 16).ok()? as f64,
    ))
}

/// Collect `role -> hex` from a JSON color block (only string values that
/// look like `#rrggbb`).
fn collect_palette(block: &Value, out: &mut Vec<(String, String)>) {
    let Some(map) = block.as_object() else { return };
    for (role, value) in map {
        if let Some(hex) = value.as_str() {
            if hex_rgb(hex).is_some() && !out.iter().any(|(r, _)| r == role) {
                out.push((role.clone(), hex.to_string()));
            }
        }
    }
}

/// Mean RGB distance between the DMS palette and one of our registry palettes
/// (averaged over roles both define).
fn palette_distance(dms: &[(String, String)], ours: &[(&str, &str)]) -> Option<f64> {
    let mut total = 0.0;
    let mut count = 0;
    for (role, hex) in ours {
        let Some((_, dms_hex)) = dms.iter().find(|(r, _)| r == role) else { continue };
        let (Some(a), Some(b)) = (hex_rgb(dms_hex), hex_rgb(hex)) else { continue };
        total += ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt();
        count += 1;
    }
    (count > 0).then_some(total / count as f64)
}

/// The theme name nearest to a DMS palette.
fn nearest_theme(dms: &[(String, String)]) -> Option<&'static str> {
    REGISTRY_PALETTES
        .iter()
        .filter(|(name, _)| *name != "default")
        .filter_map(|&(name, pairs)| palette_distance(dms, pairs).map(|d| (d, name)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, name)| name)
}

/// A DMS theme selection: what settings.json says is active.
#[derive(Debug, Default, PartialEq)]
pub struct DmsSelection {
    pub theme_id: Option<String>,
    pub variant: Option<String>,
    /// "dark", "light", or unknown.
    pub mode: Option<String>,
}

impl DmsSelection {
    /// Our `--theme` name for this selection: exact name match first, then the
    /// nearest registry palette by color.
    pub fn wallpaper_theme(&self, palette: &[(String, String)]) -> Option<String> {
        let id = self.theme_id.as_deref().map(kebab);
        let variant = self.variant.as_deref().map(kebab).map(|v| strip_mode(&v));

        if let Some(id) = &id {
            let modes: Vec<&str> = match self.mode.as_deref() {
                Some(m) => vec![m, "dark", "light"],
                None => vec!["dark", "light"],
            };
            for mode in &modes {
                let mut candidates = Vec::new();
                if let Some(v) = &variant {
                    candidates.push(format!("{id}-{v}-{mode}"));
                    candidates.push(format!("{id}-{v}"));
                }
                candidates.push(format!("{id}-{mode}"));
                candidates.push(id.clone());
                for c in candidates {
                    if is_known(&c) {
                        return Some(c);
                    }
                }
            }
        }

        // Nearest-color fallback for custom/unknown themes.
        nearest_theme(palette).map(str::to_string)
    }
}

/// Parse settings.json + the custom theme file into a selection and its
/// resolved palette.
pub fn read_selection() -> Result<(DmsSelection, Vec<(String, String)>), String> {
    let path = settings_json_path().ok_or("no home directory")?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let settings: Value =
        serde_json::from_str(&text).map_err(|e| format!("cannot parse settings.json: {e}"))?;

    let custom_file = settings["customThemeFile"].as_str().map(PathBuf::from);
    let registry = settings["registryThemeVariants"].clone();

    let mut sel = DmsSelection::default();
    let mut palette = Vec::new();

    if let Some(file) = &custom_file {
        if let Ok(theme_text) = std::fs::read_to_string(file) {
            if let Ok(theme) = serde_json::from_str::<Value>(&theme_text) {
                sel.theme_id = theme["id"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| file.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).map(str::to_string));

                // registryThemeVariants[id]: a string variant, or a per-mode map.
                // No entry for this theme id means no variant info: don't
                // borrow another theme's variant.
                let entry = sel.theme_id.as_ref().and_then(|id| registry.get(id));

                if let Some(entry) = entry {
                    if let Some(variant) = entry.as_str() {
                        sel.variant = Some(variant.to_string());
                    } else if entry.is_object() {
                        // Prefer dark, then light.
                        for mode in ["dark", "light"] {
                            if let Some(block) = entry.get(mode) {
                                sel.mode = Some(mode.to_string());
                                sel.variant = block["flavor"]
                                    .as_str()
                                    .or_else(|| block["id"].as_str())
                                    .map(str::to_string);
                                break;
                            }
                        }
                    }
                }

                // Resolve the active palette: the flavor's per-mode colors on
                // top of the theme's top-level per-mode colors.
                let mode = sel.mode.clone().unwrap_or_else(|| "dark".into());
                if let Some(top) = theme.get(&mode) {
                    collect_palette(top, &mut palette);
                }
                if let (Some(flavors), Some(variant)) = (
                    theme["variants"]["flavors"].as_array().or_else(|| theme["variants"]["options"].as_array()),
                    sel.variant.as_deref(),
                ) {
                    if let Some(flavor) = flavors.iter().find(|f| f["id"].as_str() == Some(variant)) {
                        if let Some(block) = flavor.get(&mode) {
                            collect_palette(block, &mut palette);
                        }
                    }
                }
            }
        }
    }

    Ok((sel, palette))
}

// ---- inotify watcher -------------------------------------------------------

/// inotify watch on the DMS config directory, filtered to settings.json.
pub struct DmsWatcher {
    fd: OwnedFd,
}

impl DmsWatcher {
    pub fn new() -> Option<Self> {
        let dir = dms_dir()?;
        let c_path = CString::new(dir.to_str()?).ok()?;
        unsafe {
            let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
            if fd < 0 {
                eprintln!("inotify_init1 failed: {}", std::io::Error::last_os_error());
                return None;
            }
            // Watch the directory so atomic saves (write + rename) are seen.
            let wd = libc::inotify_add_watch(
                fd,
                c_path.as_ptr(),
                libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DELETE,
            );
            if wd < 0 {
                eprintln!(
                    "inotify_add_watch({}) failed: {}",
                    dir.display(),
                    std::io::Error::last_os_error()
                );
                libc::close(fd);
                return None;
            }
            Some(Self { fd: OwnedFd::from_raw_fd(fd) })
        }
    }

    pub fn raw_fd(&self) -> i32 {
        self.fd.as_raw_fd()
    }

    /// Drain pending events; returns true if any concerned settings.json.
    pub fn drain(&self) -> bool {
        let mut buf = [0u8; 4096];
        let mut relevant = false;
        loop {
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr() as *mut _, buf.len()) };
            if n <= 0 {
                break;
            }
            let mut off = 0usize;
            while off + std::mem::size_of::<libc::inotify_event>() <= n as usize {
                let ev = unsafe { &*(buf[off..].as_ptr() as *const libc::inotify_event) };
                let name_len = ev.len as usize;
                let name_start = off + std::mem::size_of::<libc::inotify_event>();
                let name_bytes = &buf[name_start..(name_start + name_len).min(n as usize)];
                let name = name_bytes.split(|&b| b == 0).next().unwrap_or(&[]);
                if name == b"settings.json" || name.is_empty() {
                    relevant = true;
                }
                off = name_start + name_len;
            }
        }
        relevant
    }
}

/// Resolve the DMS theme to one of our theme names (if it differs from
/// `current`). Returns `(new_theme, selection)` when a change should apply.
pub fn followed_theme(current: Option<&str>) -> Option<String> {
    let (sel, palette) = match read_selection() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("follow-dux-theme: {e}");
            return None;
        }
    };
    let theme = sel.wallpaper_theme(&palette)?;
    if current == Some(theme.as_str()) {
        return None;
    }
    Some(theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette_of(name: &str) -> Vec<(String, String)> {
        REGISTRY_PALETTES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, pairs)| pairs.iter().map(|(r, h)| (r.to_string(), h.to_string())).collect())
            .unwrap()
    }

    #[test]
    fn kebab_cases() {
        assert_eq!(kebab("rosePine"), "rose-pine");
        assert_eq!(kebab("gruvboxMaterial"), "gruvbox-material");
        assert_eq!(kebab("tokyo_night"), "tokyo-night");
        assert_eq!(kebab("nord"), "nord");
    }

    #[test]
    fn name_match_prefers_flavor_then_mode() {
        let sel = DmsSelection {
            theme_id: Some("catppuccin".into()),
            variant: Some("macchiato".into()),
            mode: Some("dark".into()),
        };
        assert_eq!(sel.wallpaper_theme(&[]).as_deref(), Some("catppuccin-macchiato"));

        let sel = DmsSelection {
            theme_id: Some("rosePine".into()),
            variant: Some("rosePine".into()),
            mode: None,
        };
        assert_eq!(sel.wallpaper_theme(&[]).as_deref(), Some("rose-pine-dark"));
    }

    #[test]
    fn unmatched_theme_falls_back_to_nearest_color() {
        let sel = DmsSelection {
            theme_id: Some("myCustomTheme".into()),
            variant: None,
            mode: Some("dark".into()),
        };
        let palette = palette_of("gruvbox-material-medium-dark");
        let picked = sel.wallpaper_theme(&palette).unwrap();
        assert_eq!(picked, "gruvbox-material-medium-dark");

        // No palette and no name: no change.
        assert_eq!(sel.wallpaper_theme(&[]), None);
    }

    #[test]
    fn missing_registry_entry_does_not_borrow_another_variant() {
        let sel = DmsSelection { theme_id: Some("nord".into()), variant: None, mode: None };
        // nord maps by its own name, never via another theme's flavor.
        assert_eq!(sel.wallpaper_theme(&[]).as_deref(), Some("nord-dark"));
    }

    #[test]
    fn strip_mode_tokens() {
        assert_eq!(strip_mode("cyberdream-light"), "cyberdream");
        assert_eq!(strip_mode("moon-dark"), "moon");
    }
}
