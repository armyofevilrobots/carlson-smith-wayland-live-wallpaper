# Skills / Notes — carlson-smith-wayland-live-wallpaper

Notes captured from building this project (Wayland layer-shell live wallpaper rendering a Carlson multi-scale Truchet pattern on niri/wlroots).

## Domain: Carlson multi-scale Truchet
- Based on Christopher Carlson, “Multi-Scale Truchet Patterns” (Bridges 2018) / reference `MultiScaleTruchetPatterns.wl` behavior.
- Start with a grid of base tiles (`--tile-size`), then run subdivision passes: each candidate tile subdivides into 4 with probability `clamp(--probability * gradient_factor, 0..1)`.
- Gradient is linear over the full grid width: `left = 1 - t` (100% left, 0% right), `right = t`, `none = 1`. `radius` ramps linearly with distance from screen centre, normalised so the four corners reach 1.0; `radius-inv` inverts it. Clamp passes to `floor(log2(tile_size))`.
- Draw order: largest tiles first, smaller on top. Alternate fg/bg by subdivision depth (odd depth swaps).
- Motif = perfect matching of 8 edge connection points (2 per edge, at 1/3 and 2/3). Compute closed circuits by alternating internal/external connections; a circuit starting at an even-numbered point is ink, odd is background.
- Render circuits as arc polygons (circular arcs tangent to edge normals), filled with a **nonzero-winding** scanline rule (matches Mathematica `Polygon`; even-odd "xors" self-overlapping circuits and mangles tiles). 2x supersample then box-downsample for AA.
- Quarter-turn rotation is safe: connection points are invariant as a set under 0/90/180/270°, and arcs meet edges perpendicularly, so rotated tiles still join neighbors.

## Wayland (wlroots/niri) layer-shell background
- Stack: `wayland-client` 0.31 + `smithay-client-toolkit` 0.21 (`zwlr_layer_shell_v1`, `wl_shm`).
- Background surface: `Layer::Background`, namespace `truchet-bg` (for niri `layer-rule`), anchor `TOP|BOTTOM|LEFT|RIGHT`, `exclusive_zone(-1)`, `KeyboardInteractivity::OnDemand` (so a shift-super-click can focus it and report modifiers), size `0x0` (compositor picks).
- Lifecycle: create surface -> set layer props -> initial `commit()` with no buffer; on `configure` (provides size) create shm buffer, draw, `attach`, `damage_buffer`, `commit`. Rebuild on configure/resize.
- `wl_shm::Format::Argb8888` is B,G,R,A bytes in memory on little-endian; convert when writing PNG/debug dumps.

## smithay-client-toolkit patterns
- Use `registry_queue_init` + `delegate_registry!`/dispatch handlers; bind compositor, shm, output, layer_shell, output state.
- `SlotPool`/slot buffers: `create_buffer()` is how you get writable canvas memory. For incremental updates keep a shadow `Vec<u8>` canvas, update it, then copy into a fresh buffer per tick (pool reuses released slots). Damage only dirty rects, but attach a buffer containing the full canvas.

## Event loop / animation gotchas
- Manual loop must mirror `blocking_dispatch` ordering: `dispatch_pending` -> `flush` -> `prepare_read` -> block (`poll`) -> `read()` -> `dispatch_pending`.
- Before blocking, always `dispatch_pending()`; if `prepare_read()` returns `None`, events were queued — loop back to dispatch (don’t block or you can starve configures).
- Handle `read()` `WouldBlock` as spurious readiness (retry). Treat socket EOF / `BrokenPipe` / `ConnectionReset` as clean compositor exit. Handle `EINTR` on poll.
- For timed animation use a `timerfd` (`CLOCK_MONOTONIC`, nonblock, `TFD_CLOEXEC`) polled alongside the Wayland fd. Drain it by reading the `u64` expiration count.
- Scheduling: `batch` = 1s interval, apply `rate` ops per tick. `continuous` = interval `1/rate` seconds, apply 1 op per tick (coalesce catch-up expirations to avoid storms).

## Rendering/state design
- Keep retained render state (`Pattern`): config, tile list, RNG, a shuffled deck of all 15 motif indices, polygon sets for all 15 motifs, and the supersampled pixel buffer. Don’t regenerate the whole pattern per tick. Each tile stores its own motif index; rotation keeps it, subdivision/mutation deals new ones.
- Initial generation is deterministic (seeded splitmix64, mixed with size) so a given size/config is stable.
- Rotation/mutation operate on the live tile vec and RNG; mutation may restructure the tile list (keep it depth-sorted, largest first).

## Dirty-rect repaint (critical for correctness)
- Tile arcs intentionally overhang the tile cell by up to `size/3`; overhang pixels are required for seamless joins.
- When a tile changes (rotate/mutate), dirty rect = affected tile/parent rect expanded by `ceil(size/3)+1` (clamped to canvas).
- Repaint: clear dirty rect to bg, then redraw every tile whose **expanded bounds** intersect the dirty rect, in depth order (largest first), drawing **clipped to the dirty rect**. Then downsample/damage only that rect.
- Without expanded bounds you truncate overhang. Without clipping, a redrawn tile (including its background polygons/overhang) overpaints neighbors outside the dirty rect and corrupts curves.

## Rotation / mutation
- Rotation: pick a random tile (any scale), `rot = (rot+1) % 4`; rotation is around tile center in unit coords before scaling into the tile rect.
- Mutation: pick a random tile; roll against the same `gradient*probability`.
  - Subdivide (`roll < p`) only if `depth < max_depth` (replace with 4 children at `depth+1`, fresh random rotations). Skip if it would go below min size.
  - Join (`roll >= p`) only if `depth > 0` and the exact 4 sibling quadrants exist at the same depth (replace with parent at `depth-1`, fresh random rotation). Skip invalid/incomplete cases (no forced fallback).

## Debugging / verification
- Offline modes: `--dump` (render WxH to PNG) and `--sheet` (contact sheet of Carlson's 15 Figure 7 motifs only; no other matchings). PNG writer is dependency-free (stored deflate).
- Sheet layout: tile size 80px, gap equal to one tile, outer margin of `ceil(tile/3)+1` for arc overhang; each motif clipped to its own padded cell so neighbours cannot repaint each other.
- Verify animation on a real output with `WAYLAND_DEBUG=1` for protocol flow; screenshot an empty workspace (`niri msg action focus-workspace ...`, `grim`) before/after and diff pixels to confirm updates.
- `--debug-tiles` draws a 1px red border on tiles that have been rotated (helps visualize updates).
- Process-control gotcha: `pkill -f name$` misses instances launched with args; match the actual command/args pattern.

## Settings GUI (egui on layer-shell)
- GUI is a second layer surface on `Layer::Bottom` (above the pattern, below app windows), namespace `truchet-settings`, full-output-sized, `OnDemand` keyboard. Input region is set to just the egui window rect so clicks elsewhere pass through to the background.
- egui can't use winit/eframe here (no layer-shell support). Render headlessly: `egui` + `egui_glow` on a headless EGL/GLES context (surfaceless/pbuffer) into an FBO, `glReadPixels`, convert premultiplied RGBA→BGRA (flip Y), upload via the existing `wl_shm`/`SlotPool` path.
- **Readback Y gotcha:** `glReadPixels` is bottom-left origin; the egui window rect is top-down. Flip the read Y (`gl_y = height - y - h`) or you read the wrong (empty) region — only noticeable on large surfaces where the window doesn't fill the screen.
- **First-frame gotcha:** egui does an invisible sizing pass on frame 1, then paints on frame 2; it requests an immediate repaint. A zero `repaint_after` must arm the timerfd with ≥1ns (a zero `it_value` disarms it).
- Show triggers: shift-super-left-click on the background (pointer handler checks tracked SCT `Modifiers`), or D-Bus. Hide on Close button / `--gui-hide`.
- D-Bus: `zbus` blocking service on a background thread owns `org.carlsonsmith.Wallpaper`, interface `…GUI` (`Show`/`Hide`/`Toggle`); methods push to an mpsc channel + write an eventfd polled by the main loop. `--gui-show`/`--gui-hide` are clients handled before any Wayland/config init; error+exit(1) if no instance owns the name.
- Config: `serde`+`toml` at `~/.config/carlson-smith-wayland-live-wallpaper/config.toml` (atomic temp+rename). Precedence defaults < file < explicit CLI (clap `value_source`). GUI edits live-apply (rebuild patterns, update timers) and save; window position stored per output name + `last_output`.
- GUI theming: derive `egui::Visuals` from theme fg/bg (window/panel fill = bg, text = fg, dark/light base by bg luminance).

## CLI/config surface (current)
- `--gradient`, `--probability`, `--tile-size`, `--passes`
- `--fg`, `--bg`, `--theme` (named palettes, including themes imported from the dux-plugin-registry; explicit `--fg`/`--bg` override theme)
- `--rotation-rate` / `--rotation-type` (`batch|continuous`)
- `--mutation-rate` / `--mutation-type` (`batch|continuous`)
- `--exclude <LIST>`: comma-separated contact-sheet tile names to omit from the shuffled deck (and their inverses); a leading comma is ignored so `--exclude ,-` excludes only `-`
- `--debug-tiles`, `--dump`/`--sheet` (`--width`/`--height` for dump)
- `--gui-show` / `--gui-hide`: D-Bus client to show/hide the Settings GUI on a running instance, then exit
