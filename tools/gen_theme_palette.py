#!/usr/bin/env python3
"""Generate `src/settings/theme_palette.rs` from the duxlabs theme registry.

For every theme name accepted by `--theme` (the `ThemeArg` variants), capture the
*full* color palette from that theme's `theme.json` (background, surface, surface
containers, primary, outline, error/warning, ...) — not just the fg/bg pair used
for the wallpaper pattern. The Settings GUI resolves its egui colorscheme from
these palettes, matched by the same theme name.

The naming algorithm must stay in sync with the one that generated `ThemeArg`
(src/settings/theme.rs): this script cross-checks both lists and refuses to
write anything if they disagree.

Usage:
    python3 tools/gen_theme_palette.py [themes.json]

`themes.json` is a map of registry folder name -> parsed `theme.json`; download
it with:

    curl -s https://api.github.com/repos/duxlabs-dev/dux-plugin-registry/contents/themes \
      | python3 -c '...fetch each themes/<name>/theme.json...'

A cached copy lives at /tmp/opencode/themes.json. If the argument is omitted the
script downloads the registry fresh.
"""

import json
import re
import subprocess
import sys
import unicodedata
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
THEME_RS = REPO / "src" / "settings" / "theme.rs"
OUT = REPO / "src" / "settings" / "theme_palette.rs"

# Roles consumed by the egui colorscheme (the GUI's visuals builder).
ROLES = [
    "background", "backgroundText",
    "surface", "surfaceText",
    "surfaceVariant", "surfaceVariantText",
    "surfaceContainerLowest", "surfaceContainerLow", "surfaceContainer",
    "surfaceContainerHigh", "surfaceContainerHighest",
    "primary", "primaryContainer", "outline",
    "error", "warning", "info",
]

# Built-in themes that predate the registry import (gruvbox kept its own colors).
BUILT_IN_FG_BG = {
    "nord-dark": ("#2e3440", "#3b4252"),
    "nord-light": ("#c2d0e7", "#e5e9f0"),
    "gruvbox-dark": ("#d7a657", "#1d2021"),
    "gruvbox-light": ("#f3eac7", "#f9f5d7"),
}
BUILT_IN_DERIVED = set(BUILT_IN_FG_BG) | {"default"}

HEX = re.compile(r"^#[0-9a-fA-F]{6}$")


def slug(s: str) -> str:
    s = s.replace("&", " and ")
    s = unicodedata.normalize("NFKD", s).encode("ascii", "ignore").decode().lower()
    s = re.sub(r"[^a-z0-9]+", "-", s).strip("-")
    return re.sub(r"-+", "-", s)


def strip_mode_tokens(s: str) -> str:
    return "-".join(p for p in s.split("-") if p not in ("dark", "light"))


def pick(colors: dict, role: str):
    v = colors.get(role)
    if isinstance(v, str) and HEX.match(v):
        return v
    return None


def palette_of(colors: dict):
    return [(role, pick(colors, role)) for role in ROLES if pick(colors, role)]


def entries_from_registry(data: dict):
    """Same naming algorithm as the ThemeArg generator (minus the built-ins)."""
    skip_folders = {"catppuccin", "nord"}
    existing = {
        "nord", "nord-dark", "nord-light",
        "catppuccin-mocha", "catppuccin-macchiato", "catppuccin-frappe", "catppuccin-latte",
        "gruvbox-dark", "gruvbox-light",
    }
    out = {}
    for folder, t in sorted(data.items()):
        if folder in skip_folders or not isinstance(t, dict):
            continue
        base = slug(t.get("name", folder))

        for mode in ("dark", "light"):
            m = t.get(mode)
            if isinstance(m, dict) and m.get("surface") and m.get("background"):
                name = base if base.endswith("-" + mode) else base + "-" + mode
                if name not in existing:
                    out[name] = palette_of(m)

        variants = t.get("variants")
        if not isinstance(variants, dict):
            continue
        subs = variants.get("flavors") or variants.get("options") or []
        name_slugs = [slug(f.get("name", "")) for f in subs if isinstance(f, dict)]
        dup = len(set(name_slugs)) < len(name_slugs)
        for f in subs:
            if not isinstance(f, dict):
                continue
            fid, fname = f.get("id", ""), f.get("name", "")
            use_id = dup or len(slug(fname)) <= 3 or "." in fname
            sub = strip_mode_tokens(slug(fid if use_id else fname))
            if sub.startswith(base):
                sub = sub[len(base):].strip("-")
            elif sub.replace("-", "") == base.replace("-", ""):
                sub = ""
            if sub and sub == base.split("-")[-1]:
                sub = ""
            for mode in ("dark", "light"):
                m = f.get(mode)
                if isinstance(m, dict) and m.get("surface") and m.get("background"):
                    name = base + ("-" + sub if sub else "") + "-" + mode
                    if name not in existing:
                        out[name] = palette_of(m)
    return out


def built_in_entries(data: dict):
    out = {}

    def take(folder, sel):
        t = data.get(folder, {})
        colors = t.get(sel) if isinstance(t, dict) else None
        return palette_of(colors) if colors else None

    out["nord-dark"] = take("nord", "dark")
    out["nord-light"] = take("nord", "light")
    cat = data.get("catppuccin", {}).get("variants", {}).get("flavors", [])
    flavors = {f.get("id"): f for f in cat if isinstance(f, dict)}
    out["catppuccin-mocha"] = palette_of(flavors["mocha"]["dark"])
    out["catppuccin-macchiato"] = palette_of(flavors["macchiato"]["dark"])
    out["catppuccin-frappe"] = palette_of(flavors["frappe"]["dark"])
    out["catppuccin-latte"] = palette_of(flavors["latte"]["light"])

    # Pre-registry themes: derive a small palette from their fg/bg pair.
    def derive(name):
        fg, bg = BUILT_IN_FG_BG[name]
        return [("background", bg), ("backgroundText", fg),
                ("surface", bg), ("surfaceText", fg),
                ("primary", fg), ("outline", fg)]

    for name in ("gruvbox-dark", "gruvbox-light"):
        out[name] = derive(name)
    out["default"] = derive("gruvbox-dark")  # replaced below with the real default
    out["default"] = [("background", "#22304f"), ("backgroundText", "#000000"),
                      ("surface", "#22304f"), ("surfaceText", "#000000"),
                      ("primary", "#000000"), ("outline", "#000000")]
    return out


def theme_arg_names():
    text = THEME_RS.read_text()
    return re.findall(r'#\[value\(name = "([^"]+)"\)\]', text)


def emit(palettes: dict, names: list):
    lines = []
    lines.append("//! Theme color palettes for the egui Settings colorscheme.")
    lines.append("//!")
    lines.append("//! GENERATED by `tools/gen_theme_palette.py` from the duxlabs theme registry")
    lines.append("//! (https://github.com/duxlabs-dev/dux-plugin-registry/tree/master/themes).")
    lines.append("//! Regenerate after adding themes; do not edit by hand.")
    lines.append("//!")
    lines.append("//! Entries map the CLI theme name (as in `Settings::theme`) to every color")
    lines.append("//! role the registry defines for it — the full palette, not just the")
    lines.append("//! surface/background pair used for the wallpaper pattern.")
    lines.append("")
    lines.append("/// `(theme name, [(role, hex)])` — only roles the theme defines are listed;")
    lines.append("/// [`resolve_palette`] fills the gaps.")
    lines.append("pub static REGISTRY_PALETTES: &[(&str, &[(&str, &str)])] = &[")
    for name in names:
        pairs = palettes[name]
        inner = ", ".join(f'("{r}", "{h}")' for r, h in pairs)
        lines.append(f'    ("{name}", &[{inner}]),')
    lines.append("];")
    lines.append("")
    return "\n".join(lines) + "\n"


def main():
    args = sys.argv[1:]
    if args:
        data = json.loads(Path(args[0]).read_text())
    else:
        raw = subprocess.run(
            ["curl", "-s", "https://api.github.com/repos/duxlabs-dev/dux-plugin-registry/contents/themes"],
            capture_output=True, text=True, check=True).stdout
        folders = [i["name"] for i in json.loads(raw) if i.get("type") == "dir"]
        data = {}
        for name in folders:
            url = f"https://raw.githubusercontent.com/duxlabs-dev/dux-plugin-registry/master/themes/{name}/theme.json"
            r = subprocess.run(["curl", "-s", url], capture_output=True, text=True, check=True)
            try:
                data[name] = json.loads(r.stdout)
            except json.JSONDecodeError:
                print(f"warning: could not parse {name}/theme.json", file=sys.stderr)

    registry = entries_from_registry(data)
    built_in = built_in_entries(data)

    palettes = {**registry, **built_in}
    names = theme_arg_names()
    if "default" not in names:
        names = names + ["default"]

    missing = [n for n in names if n not in palettes or not palettes[n]]
    extra = [n for n in palettes if n not in names]
    if missing or extra:
        print("theme name mismatch; refusing to write:", file=sys.stderr)
        print("  missing palettes:", missing, file=sys.stderr)
        print("  unused palettes: ", extra, file=sys.stderr)
        sys.exit(1)

    OUT.write_text(emit(palettes, names))
    print(f"wrote {OUT} ({len(names)} palettes)")


if __name__ == "__main__":
    main()
