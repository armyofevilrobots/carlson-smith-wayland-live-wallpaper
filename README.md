# Carlson Smith Animated Wallpaper for Wayland
Looks great with DMS/DUX+niri, but will work on hyprland/sway/etc.

## TL;DR:
Animated wallpaper for Wayland/Niri/etc. Displays Carlson-Smith truchets with a variety of scales and themes. Includes a GUI for configuration. Can intelligently match the closest theme to Dux's theme settings. Also includes freedesktop application files and icons for easy use. Rendering is done via WGPU to improve performance, and keep CPU utilization low (uses about 0.3% CPU on my system).

## Tiling
<a href="media/tiling-carlson-smith.gif?raw=1"><img src="media/tiling-carlson-smith.gif" alt="Carlson-Smith (square tiling)" width="384"></a> <a href="media/tiling-hexagonal-carlson-smith.gif?raw=1"><img src="media/tiling-hexagonal-carlson-smith.gif" alt="Hexagonal Carlson-Smith" width="384"></a>

Choose **Carlson-Smith** (the classic square tiling) or **Hexagonal Carlson-Smith** with `--tiling`
or the **Tiling** accordion in the Settings GUI (directly below Theme). Hexagonal Carlson-Smith arranges
flat-top hexagons on a hexagonal lattice; each cell can recursively decompose into equal-area sets of
diamonds and triangles:
- Hexagon -> 3 diamonds, or 6 triangles
- Diamond -> 2 triangles, or a hexagon + 2 triangles
- Triangle -> 4 triangles, or a hexagon + 3 triangles

Hexagonal mode uses the hex/diamond/triangle motif families from the reference `hexrecur` design set,
and works with the same mappings, subdivision settings, presets and animations as the square tiling. A decomposition
is skipped when its new round motif elements would put circles of two different diameters at the same point as the
circles already in the pattern.
The generated motif atlas is in [`media/hex-motif-atlas.png`](media/hex-motif-atlas.png).
The **Outline hex tiles** option in Advanced (also `--outline-hex-tiles`) draws each tile's notional hexagon, diamond or triangle boundary in red, without outlining motif overhang.
When Hexagonal Carlson-Smith is selected, the Subdivision strategy list also offers **tri-mirror** and **tri-mirror-radius**:
- **tri-mirror**: the 60° triangle from the screen's left edge to its centre and up-left is decomposed at the probability rate, then mirrored across its up-left edge and rotated 120°/240° to build a regular hexagon.
- **tri-mirror-radius**: every tile is decomposed `subdivision_passes` times, then tiles are decomposed again once per ring of `radius × tile_size` their corners lie entirely outside. The **Radius** slider (default 4.0, range 0.25–16.0; `--tri-mirror-radius`) controls the ring spacing.

Switching back to square Carlson-Smith hides both options and resets the strategy to `symmetric-in`.
The Settings GUI's **Exclude motifs** section follows the active tiling: Carlson-Smith shows the 16 square
motifs (`exclude` in `config.toml`), and Hexagonal Carlson-Smith shows the 10 hex/diamond/triangle motif families
(`hex_exclude`) grouped by shape (hexagons, diamonds, triangles). Each motif is shown twice: the regular tile and
its inverted variant, with the inverse marked by a trailing `!` (for example `+!` or `hex-sixdotsdonut!`). Regular
and inverted variants are excluded independently (the old family-level configs are migrated by adding the `!`
names). Set `tiling = "hexagonal-carlson-smith"` in `config.toml` (the default is `tiling = "carlson-smith"`).

## Mappings
Choose with `--mapping` (or the Mapping dropdown in the Settings GUI). The same pattern under each screen mapping:

<a href="media/mapping-linear.gif?raw=1"><img src="media/mapping-linear.gif" alt="Linear" width="256"></a> <a href="media/mapping-hyperbolic.gif?raw=1"><img src="media/mapping-hyperbolic.gif" alt="Hyperbolic" width="256"></a> <a href="media/mapping-gravity.gif?raw=1"><img src="media/mapping-gravity.gif" alt="Gravity" width="256"></a> <a href="media/mapping-spin.gif?raw=1"><img src="media/mapping-spin.gif" alt="Spin" width="256"></a> <a href="media/mapping-zoom.gif?raw=1"><img src="media/mapping-zoom.gif" alt="Zoom" width="256"></a> <a href="media/mapping-sinusoidal.gif?raw=1"><img src="media/mapping-sinusoidal.gif" alt="Sinusoidal" width="256"></a> <a href="media/mapping-sinusoidal-angle.gif?raw=1"><img src="media/mapping-sinusoidal-angle.gif" alt="Sinusoidal-angle (45°)" width="256"></a> <a href="media/mapping-perlin-displacement.gif?raw=1"><img src="media/mapping-perlin-displacement.gif" alt="Perlin-displacement" width="256"></a>

- **Linear** (default) — straight Euclidean tiling.
- **Hyperbolic** — conformal hyperbolic warp; cells shrink toward two opposite ideal points, like hyperbolic graph paper in the Poincaré disk. `--hyperbolic-scale` scales the pole distance (default 1.0; 2.0 is calculated as if the screen were twice as wide).
- **Gravity** — gravity-well warp; the pattern is stretched along the surface of a `1/R` potential funnel and wound around it by an orbital swirl (`--gravity-radius`, `--gravity-depth`, `--gravity-swirl`).
- **Spin** — pure rotation of the whole tile field around the centre (`--spin-rate`, 0.0–0.25 full rotations per second, default 0 = static).
- **Zoom** — zooms around the screen centre by dividing coordinates by the zoom factor: `--zoom-amplitude` (0.5–2.0, default 1.5) sets the zoom factor and `--zoom-rate` (0 = apply the amplitude directly, otherwise 0.05–1.0 Hz) makes the zoom smoothly oscillate between 1.0 and the amplitude.
- **Sinusoidal** — radial ripple; coordinates are scaled about the screen centre by `1 + amplitude · sin(distance in tiles · scale − phase)` (`--sinusoidal-amplitude`, limited to ±0.25; `--sinusoidal-scale`; `--sinusoidal-cycle`, per sinusoidal mapping, cycles the phase through 2π per second at the centre, default 0 = static, positive moves waves outward, negative inward).
- **Sinusoidal-angle** — one-dimensional ripple along `--sinusoidal-angle` degrees (0° = X axis, 90° = Y axis; the preview uses 45°), otherwise the same as Sinusoidal (including `--sinusoidal-cycle`).
- **Perlin-displacement** — smooth wavy displacement by two independent 3D Perlin noise fields (one for x, one for y with different seeds), configured with `--perlin-octaves`, `--perlin-amplitude`, `--perlin-scale` and `--perlin-rate` (moves the sampling plane through z for a crawling-noise effect).

Mappings can be chained. In the Settings GUI, the **Tiling**, **Subdivision** and **Mapping** accordions appear below **Theme**; each mapping is its own accordion inside Mapping (drag the grip to reorder, use the trashcan to remove, and "Add another mapping" appends one, with every mapping option including Cycle (Hz) inside its accordion). On the command line, separate mappings with `--next-mapping`; each segment starts from the defaults, and the list order is the visual pipeline order (the first mapping is applied to the tiles, the second to that output, and so on):

```sh
carlson-smith-wayland-live-wallpaper \
  --mapping hyperbolic \
  --next-mapping --mapping perlin-displacement --perlin-octaves 5 \
  --next-mapping --mapping sinusoidal --sinusoidal-amplitude 0.2 --sinusoidal-scale 1.5
```

In `config.toml` the chain is stored as `[[mappings]]` tables; older flat single-mapping keys are migrated automatically. Each mapping entry in the GUI also has a Material-style toggle (left of the trashcan, showing the Google Fonts toggle-on/toggle-off icon): it keeps all of that mapping's settings but ignores it when the effective mapping chain is computed; if every mapping is disabled the chain falls back to a single Linear mapping.

## Available Themes
#### Yes, there are a lot. I'm sorry for your scroll finger. It's a long trip to the install docs.

<a href="media/screen-catppuccin-frappe.gif?raw=1"><img src="media/screen-catppuccin-frappe.gif" alt="Catppuccin Frappe" width="128"></a> <a href="media/screen-catppuccin-latte.gif?raw=1"><img src="media/screen-catppuccin-latte.gif" alt="Catppuccin Latte" width="128"></a> <a href="media/screen-catppuccin-macchiato.gif?raw=1"><img src="media/screen-catppuccin-macchiato.gif" alt="Catppuccin Macchiato" width="128"></a> <a href="media/screen-catppuccin-mocha.gif?raw=1"><img src="media/screen-catppuccin-mocha.gif" alt="Catppuccin Mocha" width="128"></a> <a href="media/screen-gruvbox-dark.gif?raw=1"><img src="media/screen-gruvbox-dark.gif" alt="Gruvbox Dark" width="128"></a> <a href="media/screen-gruvbox-light.gif?raw=1"><img src="media/screen-gruvbox-light.gif" alt="Gruvbox Light" width="128"></a> <a href="media/screen-nord-dark.gif?raw=1"><img src="media/screen-nord-dark.gif" alt="Nord Dark" width="128"></a> <a href="media/screen-nord-light.gif?raw=1"><img src="media/screen-nord-light.gif" alt="Nord Light" width="128"></a> <a href="media/screen-amoled-black-dark.gif?raw=1"><img src="media/screen-amoled-black-dark.gif" alt="Amoled Black Dark" width="128"></a> <a href="media/screen-amoled-black-light.gif?raw=1"><img src="media/screen-amoled-black-light.gif" alt="Amoled Black Light" width="128"></a> <a href="media/screen-amoled-noir-night-dark.gif?raw=1"><img src="media/screen-amoled-noir-night-dark.gif" alt="Amoled Noir Night Dark" width="128"></a> <a href="media/screen-amoled-noir-paper-light.gif?raw=1"><img src="media/screen-amoled-noir-paper-light.gif" alt="Amoled Noir Paper Light" width="128"></a> <a href="media/screen-arc-darkest-dark.gif?raw=1"><img src="media/screen-arc-darkest-dark.gif" alt="Arc Darkest Dark" width="128"></a> <a href="media/screen-arc-darkest-light.gif?raw=1"><img src="media/screen-arc-darkest-light.gif" alt="Arc Darkest Light" width="128"></a> <a href="media/screen-astral-journey-blackhole-dark.gif?raw=1"><img src="media/screen-astral-journey-blackhole-dark.gif" alt="Astral Journey Blackhole Dark" width="128"></a> <a href="media/screen-astral-journey-supernova-light.gif?raw=1"><img src="media/screen-astral-journey-supernova-light.gif" alt="Astral Journey Supernova Light" width="128"></a> <a href="media/screen-bru-espresso-dark.gif?raw=1"><img src="media/screen-bru-espresso-dark.gif" alt="Bru Espresso Dark" width="128"></a> <a href="media/screen-bru-latte-light.gif?raw=1"><img src="media/screen-bru-latte-light.gif" alt="Bru Latte Light" width="128"></a> <a href="media/screen-caelus-dark.gif?raw=1"><img src="media/screen-caelus-dark.gif" alt="Caelus Dark" width="128"></a> <a href="media/screen-caelus-light.gif?raw=1"><img src="media/screen-caelus-light.gif" alt="Caelus Light" width="128"></a> <a href="media/screen-creamy-schedule-dark.gif?raw=1"><img src="media/screen-creamy-schedule-dark.gif" alt="Creamy Schedule Dark" width="128"></a> <a href="media/screen-creamy-schedule-light.gif?raw=1"><img src="media/screen-creamy-schedule-light.gif" alt="Creamy Schedule Light" width="128"></a> <a href="media/screen-crimson-voltage-dark.gif?raw=1"><img src="media/screen-crimson-voltage-dark.gif" alt="Crimson Voltage Dark" width="128"></a> <a href="media/screen-crimson-voltage-light.gif?raw=1"><img src="media/screen-crimson-voltage-light.gif" alt="Crimson Voltage Light" width="128"></a> <a href="media/screen-cyberdream-dark.gif?raw=1"><img src="media/screen-cyberdream-dark.gif" alt="Cyberdream Dark" width="128"></a> <a href="media/screen-cyberdream-light.gif?raw=1"><img src="media/screen-cyberdream-light.gif" alt="Cyberdream Light" width="128"></a> <a href="media/screen-cyberdream-muted-dark.gif?raw=1"><img src="media/screen-cyberdream-muted-dark.gif" alt="Cyberdream Muted Dark" width="128"></a> <a href="media/screen-dank-violet-dark.gif?raw=1"><img src="media/screen-dank-violet-dark.gif" alt="Dank Violet Dark" width="128"></a> <a href="media/screen-dank-violet-light.gif?raw=1"><img src="media/screen-dank-violet-light.gif" alt="Dank Violet Light" width="128"></a> <a href="media/screen-darkmatter-dark.gif?raw=1"><img src="media/screen-darkmatter-dark.gif" alt="Darkmatter Dark" width="128"></a> <a href="media/screen-darkmatter-light.gif?raw=1"><img src="media/screen-darkmatter-light.gif" alt="Darkmatter Light" width="128"></a> <a href="media/screen-deep-dark-voltage-dark.gif?raw=1"><img src="media/screen-deep-dark-voltage-dark.gif" alt="Deep Dark Voltage Dark" width="128"></a> <a href="media/screen-deep-dark-voltage-light.gif?raw=1"><img src="media/screen-deep-dark-voltage-light.gif" alt="Deep Dark Voltage Light" width="128"></a> <a href="media/screen-deep-sage-dark.gif?raw=1"><img src="media/screen-deep-sage-dark.gif" alt="Deep Sage Dark" width="128"></a> <a href="media/screen-deep-sage-light.gif?raw=1"><img src="media/screen-deep-sage-light.gif" alt="Deep Sage Light" width="128"></a> <a href="media/screen-deepmono-mono-dark.gif?raw=1"><img src="media/screen-deepmono-mono-dark.gif" alt="Deepmono Mono Dark" width="128"></a> <a href="media/screen-deepmono-mono-light.gif?raw=1"><img src="media/screen-deepmono-mono-light.gif" alt="Deepmono Mono Light" width="128"></a> <a href="media/screen-detroit67-dark.gif?raw=1"><img src="media/screen-detroit67-dark.gif" alt="Detroit67 Dark" width="128"></a> <a href="media/screen-detroit67-light.gif?raw=1"><img src="media/screen-detroit67-light.gif" alt="Detroit67 Light" width="128"></a> <a href="media/screen-detroit87-dark.gif?raw=1"><img src="media/screen-detroit87-dark.gif" alt="Detroit87 Dark" width="128"></a> <a href="media/screen-detroit87-light.gif?raw=1"><img src="media/screen-detroit87-light.gif" alt="Detroit87 Light" width="128"></a> <a href="media/screen-dracula-dark.gif?raw=1"><img src="media/screen-dracula-dark.gif" alt="Dracula Dark" width="128"></a> <a href="media/screen-dracula-light.gif?raw=1"><img src="media/screen-dracula-light.gif" alt="Dracula Light" width="128"></a> <a href="media/screen-everforest-hard-dark.gif?raw=1"><img src="media/screen-everforest-hard-dark.gif" alt="Everforest Hard Dark" width="128"></a> <a href="media/screen-everforest-hard-light.gif?raw=1"><img src="media/screen-everforest-hard-light.gif" alt="Everforest Hard Light" width="128"></a> <a href="media/screen-everforest-medium-dark.gif?raw=1"><img src="media/screen-everforest-medium-dark.gif" alt="Everforest Medium Dark" width="128"></a> <a href="media/screen-everforest-medium-light.gif?raw=1"><img src="media/screen-everforest-medium-light.gif" alt="Everforest Medium Light" width="128"></a> <a href="media/screen-everforest-soft-dark.gif?raw=1"><img src="media/screen-everforest-soft-dark.gif" alt="Everforest Soft Dark" width="128"></a> <a href="media/screen-everforest-soft-light.gif?raw=1"><img src="media/screen-everforest-soft-light.gif" alt="Everforest Soft Light" width="128"></a> <a href="media/screen-flexoki-dark.gif?raw=1"><img src="media/screen-flexoki-dark.gif" alt="Flexoki Dark" width="128"></a> <a href="media/screen-flexoki-light.gif?raw=1"><img src="media/screen-flexoki-light.gif" alt="Flexoki Light" width="128"></a> <a href="media/screen-gnome-adwaita-dark.gif?raw=1"><img src="media/screen-gnome-adwaita-dark.gif" alt="Gnome Adwaita Dark" width="128"></a> <a href="media/screen-gnome-adwaita-light.gif?raw=1"><img src="media/screen-gnome-adwaita-light.gif" alt="Gnome Adwaita Light" width="128"></a> <a href="media/screen-gruvbox-material-hard-dark.gif?raw=1"><img src="media/screen-gruvbox-material-hard-dark.gif" alt="Gruvbox Material Hard Dark" width="128"></a> <a href="media/screen-gruvbox-material-hard-light.gif?raw=1"><img src="media/screen-gruvbox-material-hard-light.gif" alt="Gruvbox Material Hard Light" width="128"></a> <a href="media/screen-gruvbox-material-medium-dark.gif?raw=1"><img src="media/screen-gruvbox-material-medium-dark.gif" alt="Gruvbox Material Medium Dark" width="128"></a> <a href="media/screen-gruvbox-material-medium-light.gif?raw=1"><img src="media/screen-gruvbox-material-medium-light.gif" alt="Gruvbox Material Medium Light" width="128"></a> <a href="media/screen-gruvbox-material-soft-dark.gif?raw=1"><img src="media/screen-gruvbox-material-soft-dark.gif" alt="Gruvbox Material Soft Dark" width="128"></a> <a href="media/screen-gruvbox-material-soft-light.gif?raw=1"><img src="media/screen-gruvbox-material-soft-light.gif" alt="Gruvbox Material Soft Light" width="128"></a> <a href="media/screen-gruvbox-multi-classic-hard-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-hard-dark.gif" alt="Gruvbox Multi Classic Hard Dark" width="128"></a> <a href="media/screen-gruvbox-multi-classic-hard-light.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-hard-light.gif" alt="Gruvbox Multi Classic Hard Light" width="128"></a> <a href="media/screen-gruvbox-multi-classic-medium-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-medium-dark.gif" alt="Gruvbox Multi Classic Medium Dark" width="128"></a> <a href="media/screen-gruvbox-multi-classic-medium-light.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-medium-light.gif" alt="Gruvbox Multi Classic Medium Light" width="128"></a> <a href="media/screen-gruvbox-multi-classic-soft-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-soft-dark.gif" alt="Gruvbox Multi Classic Soft Dark" width="128"></a> <a href="media/screen-gruvbox-multi-classic-soft-light.gif?raw=1"><img src="media/screen-gruvbox-multi-classic-soft-light.gif" alt="Gruvbox Multi Classic Soft Light" width="128"></a> <a href="media/screen-gruvbox-multi-material-hard-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-material-hard-dark.gif" alt="Gruvbox Multi Material Hard Dark" width="128"></a> <a href="media/screen-gruvbox-multi-material-hard-light.gif?raw=1"><img src="media/screen-gruvbox-multi-material-hard-light.gif" alt="Gruvbox Multi Material Hard Light" width="128"></a> <a href="media/screen-gruvbox-multi-material-medium-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-material-medium-dark.gif" alt="Gruvbox Multi Material Medium Dark" width="128"></a> <a href="media/screen-gruvbox-multi-material-medium-light.gif?raw=1"><img src="media/screen-gruvbox-multi-material-medium-light.gif" alt="Gruvbox Multi Material Medium Light" width="128"></a> <a href="media/screen-gruvbox-multi-material-soft-dark.gif?raw=1"><img src="media/screen-gruvbox-multi-material-soft-dark.gif" alt="Gruvbox Multi Material Soft Dark" width="128"></a> <a href="media/screen-gruvbox-multi-material-soft-light.gif?raw=1"><img src="media/screen-gruvbox-multi-material-soft-light.gif" alt="Gruvbox Multi Material Soft Light" width="128"></a> <a href="media/screen-jozi-city-nights-dark.gif?raw=1"><img src="media/screen-jozi-city-nights-dark.gif" alt="Jozi City Nights Dark" width="128"></a> <a href="media/screen-jozi-city-nights-midnight-dark.gif?raw=1"><img src="media/screen-jozi-city-nights-midnight-dark.gif" alt="Jozi City Nights Midnight Dark" width="128"></a> <a href="media/screen-jozi-city-nights-morning-light.gif?raw=1"><img src="media/screen-jozi-city-nights-morning-light.gif" alt="Jozi City Nights Morning Light" width="128"></a> <a href="media/screen-kanagawa-wave-lotus-dark.gif?raw=1"><img src="media/screen-kanagawa-wave-lotus-dark.gif" alt="Kanagawa Wave Lotus Dark" width="128"></a> <a href="media/screen-kanagawa-wave-lotus-light.gif?raw=1"><img src="media/screen-kanagawa-wave-lotus-light.gif" alt="Kanagawa Wave Lotus Light" width="128"></a> <a href="media/screen-milk-outside-a-bag-of-milk-dark.gif?raw=1"><img src="media/screen-milk-outside-a-bag-of-milk-dark.gif" alt="Milk Outside A Bag Of Milk Dark" width="128"></a> <a href="media/screen-milk-outside-a-bag-of-milk-light.gif?raw=1"><img src="media/screen-milk-outside-a-bag-of-milk-light.gif" alt="Milk Outside A Bag Of Milk Light" width="128"></a> <a href="media/screen-modus-operandi-deuteranopia-light.gif?raw=1"><img src="media/screen-modus-operandi-deuteranopia-light.gif" alt="Modus Operandi Deuteranopia Light" width="128"></a> <a href="media/screen-modus-operandi-light.gif?raw=1"><img src="media/screen-modus-operandi-light.gif" alt="Modus Operandi Light" width="128"></a> <a href="media/screen-modus-operandi-tinted-light.gif?raw=1"><img src="media/screen-modus-operandi-tinted-light.gif" alt="Modus Operandi Tinted Light" width="128"></a> <a href="media/screen-modus-operandi-tritanopia-light.gif?raw=1"><img src="media/screen-modus-operandi-tritanopia-light.gif" alt="Modus Operandi Tritanopia Light" width="128"></a> <a href="media/screen-modus-vivendi-dark.gif?raw=1"><img src="media/screen-modus-vivendi-dark.gif" alt="Modus Vivendi Dark" width="128"></a> <a href="media/screen-modus-vivendi-deuteranopia-dark.gif?raw=1"><img src="media/screen-modus-vivendi-deuteranopia-dark.gif" alt="Modus Vivendi Deuteranopia Dark" width="128"></a> <a href="media/screen-modus-vivendi-tinted-dark.gif?raw=1"><img src="media/screen-modus-vivendi-tinted-dark.gif" alt="Modus Vivendi Tinted Dark" width="128"></a> <a href="media/screen-modus-vivendi-tritanopia-dark.gif?raw=1"><img src="media/screen-modus-vivendi-tritanopia-dark.gif" alt="Modus Vivendi Tritanopia Dark" width="128"></a> <a href="media/screen-monokai-pro-classic-dark.gif?raw=1"><img src="media/screen-monokai-pro-classic-dark.gif" alt="Monokai Pro Classic Dark" width="128"></a> <a href="media/screen-monokai-pro-dark.gif?raw=1"><img src="media/screen-monokai-pro-dark.gif" alt="Monokai Pro Dark" width="128"></a> <a href="media/screen-monokai-pro-light.gif?raw=1"><img src="media/screen-monokai-pro-light.gif" alt="Monokai Pro Light" width="128"></a> <a href="media/screen-monokai-pro-machine-dark.gif?raw=1"><img src="media/screen-monokai-pro-machine-dark.gif" alt="Monokai Pro Machine Dark" width="128"></a> <a href="media/screen-monokai-pro-octagon-dark.gif?raw=1"><img src="media/screen-monokai-pro-octagon-dark.gif" alt="Monokai Pro Octagon Dark" width="128"></a> <a href="media/screen-monokai-pro-ristretto-dark.gif?raw=1"><img src="media/screen-monokai-pro-ristretto-dark.gif" alt="Monokai Pro Ristretto Dark" width="128"></a> <a href="media/screen-monokai-pro-spectrum-dark.gif?raw=1"><img src="media/screen-monokai-pro-spectrum-dark.gif" alt="Monokai Pro Spectrum Dark" width="128"></a> <a href="media/screen-monokai-pro-sun-light.gif?raw=1"><img src="media/screen-monokai-pro-sun-light.gif" alt="Monokai Pro Sun Light" width="128"></a> <a href="media/screen-neofusion-dark.gif?raw=1"><img src="media/screen-neofusion-dark.gif" alt="Neofusion Dark" width="128"></a> <a href="media/screen-neofusion-light.gif?raw=1"><img src="media/screen-neofusion-light.gif" alt="Neofusion Light" width="128"></a> <a href="media/screen-okabe-ito-dark.gif?raw=1"><img src="media/screen-okabe-ito-dark.gif" alt="Okabe Ito Dark" width="128"></a> <a href="media/screen-okabe-ito-light.gif?raw=1"><img src="media/screen-okabe-ito-light.gif" alt="Okabe Ito Light" width="128"></a> <a href="media/screen-oxeo-dark.gif?raw=1"><img src="media/screen-oxeo-dark.gif" alt="Oxeo Dark" width="128"></a> <a href="media/screen-oxeo-deep-dark.gif?raw=1"><img src="media/screen-oxeo-deep-dark.gif" alt="Oxeo Deep Dark" width="128"></a> <a href="media/screen-oxeo-deep-light.gif?raw=1"><img src="media/screen-oxeo-deep-light.gif" alt="Oxeo Deep Light" width="128"></a> <a href="media/screen-oxeo-light.gif?raw=1"><img src="media/screen-oxeo-light.gif" alt="Oxeo Light" width="128"></a> <a href="media/screen-oxocarbon-dark.gif?raw=1"><img src="media/screen-oxocarbon-dark.gif" alt="Oxocarbon Dark" width="128"></a> <a href="media/screen-oxocarbon-light.gif?raw=1"><img src="media/screen-oxocarbon-light.gif" alt="Oxocarbon Light" width="128"></a> <a href="media/screen-peace-and-quiet-dark.gif?raw=1"><img src="media/screen-peace-and-quiet-dark.gif" alt="Peace And Quiet Dark" width="128"></a> <a href="media/screen-peace-and-quiet-light.gif?raw=1"><img src="media/screen-peace-and-quiet-light.gif" alt="Peace And Quiet Light" width="128"></a> <a href="media/screen-petrichor-dark.gif?raw=1"><img src="media/screen-petrichor-dark.gif" alt="Petrichor Dark" width="128"></a> <a href="media/screen-petrichor-light.gif?raw=1"><img src="media/screen-petrichor-light.gif" alt="Petrichor Light" width="128"></a> <a href="media/screen-poimandres-colorful-dark.gif?raw=1"><img src="media/screen-poimandres-colorful-dark.gif" alt="Poimandres Colorful Dark" width="128"></a> <a href="media/screen-poimandres-colorful-light.gif?raw=1"><img src="media/screen-poimandres-colorful-light.gif" alt="Poimandres Colorful Light" width="128"></a> <a href="media/screen-poimandres-m3e-dark.gif?raw=1"><img src="media/screen-poimandres-m3e-dark.gif" alt="Poimandres M3e Dark" width="128"></a> <a href="media/screen-poimandres-m3e-light.gif?raw=1"><img src="media/screen-poimandres-m3e-light.gif" alt="Poimandres M3e Light" width="128"></a> <a href="media/screen-retrobox-dark.gif?raw=1"><img src="media/screen-retrobox-dark.gif" alt="Retrobox Dark" width="128"></a> <a href="media/screen-retrobox-light.gif?raw=1"><img src="media/screen-retrobox-light.gif" alt="Retrobox Light" width="128"></a> <a href="media/screen-rose-pine-dark.gif?raw=1"><img src="media/screen-rose-pine-dark.gif" alt="Rose Pine Dark" width="128"></a> <a href="media/screen-rose-pine-dawn-dark.gif?raw=1"><img src="media/screen-rose-pine-dawn-dark.gif" alt="Rose Pine Dawn Dark" width="128"></a> <a href="media/screen-rose-pine-dawn-light.gif?raw=1"><img src="media/screen-rose-pine-dawn-light.gif" alt="Rose Pine Dawn Light" width="128"></a> <a href="media/screen-rose-pine-light.gif?raw=1"><img src="media/screen-rose-pine-light.gif" alt="Rose Pine Light" width="128"></a> <a href="media/screen-rose-pine-moon-dark.gif?raw=1"><img src="media/screen-rose-pine-moon-dark.gif" alt="Rose Pine Moon Dark" width="128"></a> <a href="media/screen-rose-pine-moon-light.gif?raw=1"><img src="media/screen-rose-pine-moon-light.gif" alt="Rose Pine Moon Light" width="128"></a> <a href="media/screen-sayafushi-dark.gif?raw=1"><img src="media/screen-sayafushi-dark.gif" alt="Sayafushi Dark" width="128"></a> <a href="media/screen-sayafushi-light.gif?raw=1"><img src="media/screen-sayafushi-light.gif" alt="Sayafushi Light" width="128"></a> <a href="media/screen-solarized-osaka-night-dark.gif?raw=1"><img src="media/screen-solarized-osaka-night-dark.gif" alt="Solarized Osaka Night Dark" width="128"></a> <a href="media/screen-solarized-osaka-night-light.gif?raw=1"><img src="media/screen-solarized-osaka-night-light.gif" alt="Solarized Osaka Night Light" width="128"></a> <a href="media/screen-steam-deck-dark.gif?raw=1"><img src="media/screen-steam-deck-dark.gif" alt="Steam Deck Dark" width="128"></a> <a href="media/screen-steam-deck-light.gif?raw=1"><img src="media/screen-steam-deck-light.gif" alt="Steam Deck Light" width="128"></a> <a href="media/screen-synthwave-electric-dark.gif?raw=1"><img src="media/screen-synthwave-electric-dark.gif" alt="Synthwave Electric Dark" width="128"></a> <a href="media/screen-synthwave-electric-light.gif?raw=1"><img src="media/screen-synthwave-electric-light.gif" alt="Synthwave Electric Light" width="128"></a> <a href="media/screen-teenkoii-dark.gif?raw=1"><img src="media/screen-teenkoii-dark.gif" alt="Teenkoii Dark" width="128"></a> <a href="media/screen-teenkoii-light.gif?raw=1"><img src="media/screen-teenkoii-light.gif" alt="Teenkoii Light" width="128"></a> <a href="media/screen-tokyo-night-dark.gif?raw=1"><img src="media/screen-tokyo-night-dark.gif" alt="Tokyo Night Dark" width="128"></a> <a href="media/screen-tokyo-night-light.gif?raw=1"><img src="media/screen-tokyo-night-light.gif" alt="Tokyo Night Light" width="128"></a> <a href="media/screen-tokyonight-dark.gif?raw=1"><img src="media/screen-tokyonight-dark.gif" alt="Tokyonight Dark" width="128"></a> <a href="media/screen-tokyonight-dark-light.gif?raw=1"><img src="media/screen-tokyonight-dark-light.gif" alt="Tokyonight Dark Light" width="128"></a> <a href="media/screen-tokyonight-night-and-moon-dark.gif?raw=1"><img src="media/screen-tokyonight-night-and-moon-dark.gif" alt="Tokyonight Night And Moon Dark" width="128"></a> <a href="media/screen-tokyonight-night-and-moon-light.gif?raw=1"><img src="media/screen-tokyonight-night-and-moon-light.gif" alt="Tokyonight Night And Moon Light" width="128"></a> <a href="media/screen-tokyonight-storm-dark.gif?raw=1"><img src="media/screen-tokyonight-storm-dark.gif" alt="Tokyonight Storm Dark" width="128"></a> <a href="media/screen-tokyonight-storm-light.gif?raw=1"><img src="media/screen-tokyonight-storm-light.gif" alt="Tokyonight Storm Light" width="128"></a> <a href="media/screen-umbrella-corporation-dark.gif?raw=1"><img src="media/screen-umbrella-corporation-dark.gif" alt="Umbrella Corporation Dark" width="128"></a> <a href="media/screen-umbrella-corporation-light.gif?raw=1"><img src="media/screen-umbrella-corporation-light.gif" alt="Umbrella Corporation Light" width="128"></a> <a href="media/screen-valua-dark.gif?raw=1"><img src="media/screen-valua-dark.gif" alt="Valua Dark" width="128"></a> <a href="media/screen-valua-light.gif?raw=1"><img src="media/screen-valua-light.gif" alt="Valua Light" width="128"></a>

## Installation

From a checkout of this repository:

### Arch Linux

```sh
make archinstall
```

This runs `makepkg -si` with the included `PKGBUILD`, building both the daemon and the Settings GUI and installing them (plus icons and desktop entries) under `/usr`.

### Other Linux

```sh
make install
```

As a normal user this installs to `~/.local`: binaries in `~/.local/bin`, desktop entries and icons under `~/.local/share`. As root (`sudo make install`) it installs to `/usr/local` instead. Use `make install PREFIX=/some/where` to choose another prefix.

Both methods need a Rust toolchain (`cargo`) plus Wayland, libxkbcommon and EGL/GLES at runtime.


## Usage

By far the easiest way to launch this is by running the install and then using your application launcher or
spotlight-alike to run `CSW-wallpaper` or `CSW-wallpaper-settings` to configure it. If you would rather just
launch it from thee cmdline, the usage details are below. The GUI settings app uses the same terms as the help
below, to explain what all those dials _do_.

The live background is rendered with wgpu (Vulkan preferred, GLES fallback) when a GPU adapter is available; the CPU
only rasterises the tile source, and the mapping/deformation is applied in a fragment shader. If wgpu cannot be
initialised, the daemon logs a warning and falls back to software rendering.

```text
Wayland layer-shell background with a Carlson multi-scale Truchet pattern

Usage: carlson-smith-wayland-live-wallpaper [OPTIONS]

Options:
      --sheet <SHEET>
          Write a debug contact sheet of the active tiling's tile motifs (square Carlson motifs, or the hexagonal motif families) to this PNG and exit

      --dump <DUMP>
          Render a single static frame to this PNG and exit (uses --width/--height)

      --width <WIDTH>
          Width for --dump (pixels)
          
          [default: 1920]

      --height <HEIGHT>
          Height for --dump (pixels)
          
          [default: 1080]

      --mapping <MAPPING>
          Mapping to apply to the tiles: linear, hyperbolic, gravity, spin, zoom, sinusoidal, sinusoidal-angle or perlin-displacement (default: linear). Use `--next-mapping` to start another mapping in the chain

          Possible values:
          - linear:              Straight Euclidean tiling (default)
          - hyperbolic:          Conformal hyperbolic warp: cells shrink toward two opposite ideal points, like hyperbolic graph paper in the Poincare disk
          - gravity:             Gravity-well warp: the pattern is stretched along the surface of a 1/R potential funnel and wound around it by an orbital swirl
          - spin:                Pure rotation around the screen centre (no other distortion)
          - zoom:                Zoom around the screen centre: coordinates are divided by the zoom factor, which is either fixed or oscillates between 1.0 and the configured amplitude
          - sinusoidal:          Sinusoidal radial ripple: coordinates are scaled about the screen centre by `1 + amplitude * sin(distance in tiles * scale)`
          - sinusoidal-angle:    One-dimensional sinusoidal ripple: like `Sinusoidal`, but the distance is measured along the direction given by `sinusoidal_angle` (0 degrees = X axis, 90 degrees = Y axis) instead of radially
          - perlin-displacement: Perlin-noise displacement: coordinates are displaced by two independent Perlin noise fields (one for x, one for y) with different seeds

      --hyperbolic-scale <SCALE>
          Hyperbolic mapping: scales the pole distance (1.0 = current default; 2.0 is like a screen twice as wide, 0.1-10.0)

      --gravity-radius <FACTOR>
          Gravity mapping: throat radius as a fraction of the shorter screen side (default: 0.2)

      --gravity-depth <DEPTH>
          Gravity mapping: depth (slope multiplier at the throat) (default: 3.0)

      --gravity-swirl <RADIANS>
          Gravity mapping: swirl angle at the well centre, in radians (default: 1.2)

      --spin-rate <ROTATIONS>
          Spin mapping: full rotations per second (0.0-0.25, default: 0 = static)

      --zoom-amplitude <FACTOR>
          Zoom mapping: zoom factor (0.5-2.0, default: 1.5)

      --zoom-rate <HZ>
          Zoom mapping: oscillation rate in Hz between 1.0 and the amplitude (0 = apply amplitude directly, 0.05-1.0, default: 0)

      --sinusoidal-amplitude <AMPLITUDE>
          Sinusoidal mapping: amplitude of the coordinate scaling (-0.25 to 0.25, default: 0.25)

      --sinusoidal-scale <K>
          Sinusoidal mapping: angular scale k in radians per largest tile (default: 1.0)

      --sinusoidal-angle <DEGREES>
          Sinusoidal-angle mapping: direction in degrees, 0 = X axis, 90 = Y axis (default: 0)

      --next-mapping...
          Start another mapping in the chain; mapping options after it belong to that mapping

      --sinusoidal-cycle <HZ>
          Sinusoidal mapping: cycles of 2π per second at the display centre (-5.0 to 5.0, default: 0 = static; positive moves waves outward, negative inward)

      --perlin-octaves <N>
          Perlin-displacement mapping: number of noise octaves (1-8, default: 4)

      --perlin-amplitude <WIDTHS>
          Perlin-displacement mapping: displacement amplitude in largest-tile widths (0.0 to 1.0, default: 0.5)

      --perlin-scale <SCALE>
          Perlin-displacement mapping: noise scale in noise cells per largest tile (0.01-8.0, default: 1.0)

      --perlin-rate <RATE>
          Perlin-displacement mapping: z-plane movement in noise cells per second (0.0-5.0, default: 0 = static)

      --subdivision-strategy <SUBDIVISION_STRATEGY>
          Subdivision strategy controlling how the subdivision probability varies across the screen: uniform (none), horizontal (left/right), radial (radius/radius-inv), mirrored quadrants (symmetric-in/symmetric-out) or hexagonal TriMirror/TriMirrorRadius (tri-mirror/tri-mirror-radius; Hexagonal Carlson-Smith only)
          
          [default: symmetric-out]
          [possible values: none, left, right, radius, radius-inv, symmetric-in, symmetric-out, tri-mirror, tri-mirror-radius]

      --tiling <TILING>
          Tiling geometry: `carlson-smith` (square, default) or `hexagonal-carlson-smith`

          Possible values:
          - carlson-smith:           Carlson's square tiling (the original behaviour)
          - hexagonal-carlson-smith: Hexagonal Carlson-Smith tiling: hexagons decompose into diamonds and triangles
          
          [default: carlson-smith]

      --tri-mirror-radius <TRI_MIRROR_RADIUS>
          TriMirrorRadius ring spacing in base tile widths (0.25-16.0, default: 4.0)
          
          [default: 4]

      --probability <PROBABILITY>
          Base subdivision probability (0.0-1.0), multiplied by the subdivision-strategy factor
          
          [default: 0.9]

      --tile-size <TILE_SIZE>
          Size of the largest (level 0) tile in pixels (square side for Carlson-Smith, hex width for Hexagonal Carlson-Smith)
          
          [default: 180]

      --theme <THEME>
          Color theme (sets default fg/bg colors)
          
          [default: nord-dark]
          [possible values: nord-dark, nord-light, catppuccin-mocha, catppuccin-macchiato, catppuccin-frappe, catppuccin-latte, gruvbox-dark, gruvbox-light, amoled-black-dark, amoled-black-light, amoled-noir-night-dark, amoled-noir-paper-light, arc-darkest-dark, arc-darkest-light, astral-journey-blackhole-dark, astral-journey-supernova-light, bru-espresso-dark, bru-latte-light, caelus-dark, caelus-light, creamy-schedule-dark, creamy-schedule-light, crimson-voltage-dark, crimson-voltage-light, cyberdream-dark, cyberdream-muted-dark, cyberdream-light, dank-violet-dark, dank-violet-light, darkmatter-dark, darkmatter-light, deep-dark-voltage-dark, deep-dark-voltage-light, deepmono-mono-dark, deepmono-mono-light, deep-sage-dark, deep-sage-light, detroit67-dark, detroit67-light, detroit87-dark, detroit87-light, dracula-dark, dracula-light, everforest-hard-dark, everforest-hard-light, everforest-medium-dark, everforest-medium-light, everforest-soft-dark, everforest-soft-light, flexoki-dark, flexoki-light, gnome-adwaita-dark, gnome-adwaita-light, gruvbox-material-hard-dark, gruvbox-material-hard-light, gruvbox-material-medium-dark, gruvbox-material-medium-light, gruvbox-material-soft-dark, gruvbox-material-soft-light, gruvbox-multi-material-hard-dark, gruvbox-multi-material-medium-dark, gruvbox-multi-material-soft-dark, gruvbox-multi-classic-hard-dark, gruvbox-multi-classic-medium-dark, gruvbox-multi-classic-soft-dark, gruvbox-multi-material-hard-light, gruvbox-multi-material-medium-light, gruvbox-multi-material-soft-light, gruvbox-multi-classic-hard-light, gruvbox-multi-classic-medium-light, gruvbox-multi-classic-soft-light, jozi-city-nights-dark, jozi-city-nights-midnight-dark, jozi-city-nights-morning-light, kanagawa-wave-lotus-dark, kanagawa-wave-lotus-light, milk-outside-a-bag-of-milk-dark, milk-outside-a-bag-of-milk-light, modus-operandi-light, modus-operandi-tinted-light, modus-operandi-deuteranopia-light, modus-operandi-tritanopia-light, modus-vivendi-dark, modus-vivendi-tinted-dark, modus-vivendi-deuteranopia-dark, modus-vivendi-tritanopia-dark, monokai-pro-dark, monokai-pro-classic-dark, monokai-pro-spectrum-dark, monokai-pro-octagon-dark, monokai-pro-ristretto-dark, monokai-pro-machine-dark, monokai-pro-light, monokai-pro-sun-light, neofusion-dark, neofusion-light, okabe-ito-dark, okabe-ito-light, oxeo-dark, oxeo-light, oxeo-deep-dark, oxeo-deep-light, oxocarbon-dark, oxocarbon-light, peace-and-quiet-dark, peace-and-quiet-light, petrichor-dark, petrichor-light, poimandres-m3e-dark, poimandres-m3e-light, poimandres-colorful-dark, poimandres-colorful-light, retrobox-dark, retrobox-light, rose-pine-dark, rose-pine-light, rose-pine-moon-dark, rose-pine-moon-light, rose-pine-dawn-dark, rose-pine-dawn-light, sayafushi-dark, sayafushi-light, solarized-osaka-night-dark, solarized-osaka-night-light, steam-deck-dark, steam-deck-light, synthwave-electric-dark, synthwave-electric-light, teenkoii-dark, teenkoii-light, tokyo-night-dark, tokyo-night-light, tokyonight-dark, tokyonight-dark-light, tokyonight-night-and-moon-dark, tokyonight-night-and-moon-light, tokyonight-storm-dark, tokyonight-storm-light, umbrella-corporation-dark, umbrella-corporation-light, valua-dark, valua-light]

      --fg <FG>
          Foreground (ink/shape) color: #rrggbb or a named color. Overrides --theme

      --bg <BG>
          Background color: #rrggbb or a named color. Overrides --theme

      --passes <PASSES>
          Number of subdivision passes (levels added beyond the base grid)
          
          [default: 3]

      --rotation-rate <ROTATION_RATE>
          Random tiles to rotate per second (90 degrees for Carlson-Smith, 60 degrees for Hexagonal Carlson-Smith; 0-50; 0 = static)
          
          [default: 5]

      --rotation-type <ROTATION_TYPE>
          How rotations are scheduled: `batch` (all per second at once) or `continuous` (one tile at a time, evenly spaced)

          Possible values:
          - batch:      Apply `*-rate` operations in one batch each second
          - continuous: Apply one operation at a time, spaced evenly (default)
          
          [default: continuous]

      --resorption-rate <RESORPTION_RATE>
          Tiles to resorb per second (0-50; subdivide or rejoin; 0 = disabled)
          
          [default: 3]

      --resorption-type <RESORPTION_TYPE>
          How resorption is scheduled: `batch` or `continuous`

          Possible values:
          - batch:      Apply `*-rate` operations in one batch each second
          - continuous: Apply one operation at a time, spaced evenly (default)
          
          [default: continuous]

      --mutation-rate <MUTATION_RATE>
          Tiles to mutate per second (0-50; each replaced with a random different motif; 0 = disabled). Works like --rotation-rate, but swaps the tile shape instead of rotating it
          
          [default: 5]

      --mutation-type <MUTATION_TYPE>
          How mutations are scheduled: `batch` (all per second at once) or `continuous` (one tile at a time, evenly spaced)

          Possible values:
          - batch:      Apply `*-rate` operations in one batch each second
          - continuous: Apply one operation at a time, spaced evenly (default)
          
          [default: continuous]

      --debug-tiles
          Draw a 1px red border around tiles changed by rotation, mutation or resorption

      --outline-hex-tiles
          Draw a red outline around every hexagonal tile's notional boundary (hexagon, diamond or triangle), excluding motif overhang

      --exclude <EXCLUDE>
          Comma-separated square tile names to exclude from the background; append `!` for the inverse variant (e.g. `+!` or `!-`). Defaults to `+` and `+!`. A leading comma is ignored, so `--exclude ,-` excludes only the regular `-` tile

      --follow-dux-theme
          Follow the theme currently set in DMS/Dux (`~/.config/dms/settings.json`)

      --retry-callback-delay <RETRY_CALLBACK_DELAY>
          Retry a stalled frame callback after this long (e.g. 30s, 500ms). Retries are rate-limited to one per delay
          
          [default: 30s]

      --show-settings-on-bg-click <SHOW_SETTINGS_ON_BG_CLICK>
          Show the Settings window on Super+Shift+click on the background (`true` or `false`)
          
          [default: true]
          [possible values: true, false]

      --show-taskbar-icon <SHOW_TASKBAR_ICON>
          Show the Settings icon in the system tray/taskbar (`true` or `false`)
          
          [default: true]
          [possible values: true, false]

      --gui-show
          Ask a running instance (via D-Bus) to show the Settings GUI, then exit

      --gui-hide
          Ask a running instance (via D-Bus) to hide the Settings GUI, then exit

      --settings-bin <SETTINGS_BIN>
          Path to the Settings GUI binary (defaults to the sibling of this binary)

  -h, --help
          Print help (see a summary with '-h')
```

## Settings GUI

The Settings window is a **separate winit/eframe process** (`carlson-smith-wallpaper-settings`),
not part of the background layer. Install both binaries together — the daemon looks for the GUI
next to itself (override with `--settings-bin`).

- **Show it** by **Shift+Super+clicking** the desktop, by clicking the system tray icon
  (`csw-wallpaper-settings`, published as a StatusNotifierItem while the daemon runs), or from
  another terminal with `carlson-smith-wayland-live-wallpaper --gui-show` (hide with `--gui-hide`).
  These talk to the running daemon over D-Bus (`org.carlsonsmith.Wallpaper`); the daemon then
  spawns/closes the Settings process, which owns `org.carlsonsmith.Wallpaper.Settings` while it
  runs. Clicking the desktop while the window is already open leaves it alone; clicking the tray
  icon toggles it (closes it when it is already open).
- It is an ordinary application window: it appears in niri's window list/overview and is moved,
  resized and placed by the compositor. Give it a stable `app_id`
  (`carlson-smith-wallpaper-settings`) so niri window rules can float or position it, e.g.:

  ```kdl
  window-rule {
      match app-id="carlson-smith-wallpaper-settings";
      open-floating true;
  }
  ```
- It is themed from the selected theme's **full registry palette** (surface, containers, primary, outline,
  error/warning — not just the fg/bg pair the pattern uses), so controls stay legible on every theme.
- **Presets**: the **Presets** accordion (between Exclude motifs and Advanced) lists saved named presets; clicking one restores the Theme, Tiling, Subdivision, Mapping, Entropy and Exclude motifs sections. Each preset button is followed by a tiny circular-arrow overwrite button and a tiny trashcan icon. The overwrite button opens a confirmation dialog asking “Overwrite preset <name> with current state?” and, when confirmed, replaces that preset with the current state. The trashcan opens a confirmation dialog and deletes the preset and its TOML file when confirmed. Type a name and press **Save Preset** to store the current state as `csw-preset-<name>.toml` in `~/.config/carlson-smith-wayland-live-wallpaper/` (names starting with `csw-preset` or unusable as filenames are rejected; saving with an existing name overwrites it).
- It matches the daemon's effective config (including CLI overrides); every edit is
  written to `~/.config/carlson-smith-wayland-live-wallpaper/config.toml` and the daemon
  live-applies it within a second. After an external config edit the file becomes the source of
  truth (CLI overrides no longer re-apply for that session).
- The **"Follow DMS/Dux theme"** toggle (right under the theme selector, which it disables) makes
  the wallpaper track the theme currently set in DMS/Dux. Same as `--follow-dux-theme`: the daemon
  watches `~/.config/dms/settings.json` with inotify and switches themes whenever it changes.

## Reference

Based on Christopher Carlson's [Multi-Scale Truchet Patterns](https://christophercarlson.com/portfolio/multi-scale-truchet-patterns/).

## Tile motifs

Red outlines mark the notional tile boundaries on both contact sheets (generated with `--sheet`).

### Carlson-Smith (square)

The 15 Carlson motifs, labeled with Carlson's ASCII short names, plus the blank `0` motif (drawn as a completely transparent tile). All of these names are accepted by `--exclude`; the default exclusion list is `+` and `+!`, so the regular and inverted `+` motifs are hidden and `0` is available unless you exclude it:

![Carlson's 15 tile motifs with names](media/contact-sheet.png)

### Hexagonal Carlson-Smith

The 10 hexagonal motif families (6 hexagons, 2 diamonds, 2 triangles), labeled with their reference names. The red outlines show each motif's notional hexagon, diamond or triangle boundary, and each vertex has a white circle of radius one third of that shape's side length; inverse variants are shown in [`media/hex-motif-atlas.png`](media/hex-motif-atlas.png):

![Hexagonal Carlson-Smith tile motifs with names](media/hex-contact-sheet.png)

## License

MIT — see [LICENSE](LICENSE).

## Disclosures

This project was developed with assistance from an LLM-based coding agent.

- **Models:** Big Pickle (`opencode/big-pickle`), SubQ Savant, Qwen4, GLM5.3-flash
- **Harness/agent:** OpenCode

Theme colors were determined from the theme files at https://github.com/duxlabs-dev/dux-plugin-registry/tree/master/themes . Since these lack license files, I assumed MIT like the parent (although they are not copied in this repo, and it's ambiguous whether colorschemes can be copyrighted). Those themes were chosen since the project was designed to work with DMS/Dux, which I daily-drive.
