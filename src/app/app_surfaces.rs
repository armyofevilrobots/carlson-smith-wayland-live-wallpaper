//! Background layer surface lifecycle for [`App`]: creation per output and
//! display-sleep release/restore.

use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, SurfaceKind};
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::wl_output;
use wayland_client::QueueHandle;

use crate::app::{App, SurfaceState, NAMESPACE};

impl App {
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// Create (or recreate) the pattern surface for one output.
    pub(super) fn add_background_surface(
        &mut self,
        qh: &QueueHandle<App>,
        output: wl_output::WlOutput,
    ) {
        // One background surface per output: `new_output` can fire again
        // around sleep/wake, and duplicating the surface duplicates all
        // rendering work (pattern, textures, animation, mips).
        if self.surfaces.iter().any(|s| s.output == output) {
            return;
        }
        let wl_surface = self.compositor_state.create_surface(qh);
        let layer_surface = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Background,
            Some(NAMESPACE),
            Some(&output),
        );
        layer_surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        // -1: never move to accommodate other surfaces (full-bleed under bars),
        // which is also what niri's `place-within-backdrop` layer rule requires.
        layer_surface.set_exclusive_zone(-1);
        // OnDemand so a shift-super-click can focus us and report modifiers.
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer_surface.set_size(0, 0);
        layer_surface.wl_surface().commit();

        self.surfaces.push(SurfaceState {
            layer: layer_surface,
            output,
            buffer: None,
            width: 0,
            height: 0,
            pattern: None,
            canvas: Vec::new(),
            awaiting_frame: false,
            committed_at: None,
            pending_damage: Vec::new(),
            gpu: None,
            needs_redraw: false,
        });
    }

    /// Release the background surfaces while the displays are asleep and
    /// recreate them when they wake. Repeated states are ignored.
    ///
    /// The layer surfaces are torn down completely (a null-buffer commit is
    /// rejected by niri when the surface is re-used), so nothing of ours stays
    /// mapped on the output while it is off.
    pub fn set_asleep(&mut self, asleep: bool) {
        if self.asleep == asleep {
            return;
        }
        self.asleep = asleep;
        if asleep {
            for s in &mut self.surfaces {
                // Drop the wgpu surface before destroying the Wayland surface.
                s.gpu = None;
                if let SurfaceKind::Wlr(wlr) = s.layer.kind() {
                    wlr.destroy();
                }
                s.layer.wl_surface().destroy();
            }
            self.surfaces.clear();
            eprintln!("displays asleep: releasing background surfaces");
        } else {
            let qh = self.qh.clone();
            let outputs: Vec<wl_output::WlOutput> = self.output_state.outputs().collect();
            for output in outputs {
                self.add_background_surface(&qh, output);
            }
            self.animation_budget.reset_timing(std::time::Instant::now());
            eprintln!("displays awake: restoring background surfaces");
        }
        // Animation timers are paused while asleep and rebuilt on wake.
        self.timers_dirty = true;
    }
}
