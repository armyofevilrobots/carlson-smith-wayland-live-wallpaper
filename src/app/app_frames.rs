//! Frame-callback throttling and shm buffer commits for [`App`].

use std::time::{Duration, Instant};

use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use wayland_client::protocol::wl_shm;
use wayland_client::{Proxy, QueueHandle};

use crate::app::{App, SurfaceState};
use crate::truchet::Rect;

impl App {
    /// Upload a background surface's shadow canvas, damaging the given rects.
    ///
    /// Throttled by `wl_surface` frame callbacks: while a callback is
    /// outstanding the damage is accumulated and committed when it arrives
    /// (see [`App::on_frame_done`]). If the GPU/compositor stalls, a retry is
    /// allowed once per `retry_delay` so we can never wedge forever.
    pub(super) fn commit_surface_canvas(
        pool: &mut SlotPool,
        qh: &QueueHandle<App>,
        s: &mut SurfaceState,
        rects: &[Rect],
        retry_delay: Duration,
        now: Instant,
    ) {
        if s.width == 0 || s.height == 0 {
            return;
        }
        if s.awaiting_frame {
            let retry_due = s
                .committed_at
                .map_or(true, |t| now.duration_since(t) >= retry_delay);
            if !retry_due {
                s.pending_damage.extend_from_slice(rects);
                // Don't let the pending list grow without bound.
                if s.pending_damage.len() > 16 {
                    let union = s
                        .pending_damage
                        .iter()
                        .copied()
                        .reduce(|a, b| Rect {
                            x: a.x.min(b.x),
                            y: a.y.min(b.y),
                            w: (a.x + a.w).max(b.x + b.w) - a.x.min(b.x),
                            h: (a.y + a.h).max(b.y + b.h) - a.y.min(b.y),
                        })
                        .unwrap();
                    s.pending_damage.clear();
                    s.pending_damage.push(union);
                }
                return;
            }
        }

        let stride = (s.width * 4) as i32;
        let (new_buf, canvas) = match pool.create_buffer(
            s.width as i32,
            s.height as i32,
            stride,
            wl_shm::Format::Argb8888,
        ) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("failed to create shm buffer: {e}");
                return;
            }
        };
        canvas.copy_from_slice(&s.canvas);
        if let Err(e) = new_buf.attach_to(s.layer.wl_surface()) {
            eprintln!("failed to attach buffer: {e}");
            return;
        }
        let all_rects: Vec<Rect> = rects
            .iter()
            .copied()
            .chain(s.pending_damage.drain(..))
            .collect();
        for r in &all_rects {
            let x = r.x.min(s.width) as i32;
            let y = r.y.min(s.height) as i32;
            let rw = r.w.min(s.width.saturating_sub(r.x.min(s.width))) as i32;
            let rh = r.h.min(s.height.saturating_sub(r.y.min(s.height))) as i32;
            if rw > 0 && rh > 0 {
                s.layer.wl_surface().damage_buffer(x, y, rw, rh);
            }
        }
        // Ask the compositor to tell us when this frame is on screen; the next
        // commit waits for that callback.
        let callback_data = s.layer.wl_surface().id().protocol_id() as u64;
        s.layer.wl_surface().frame(qh, callback_data);
        s.layer.wl_surface().commit();
        s.buffer = Some(new_buf);
        s.awaiting_frame = true;
        s.committed_at = Some(now);
    }

    /// A frame callback arrived for the surface with this protocol id.
    pub fn on_frame_done(&mut self, surface_id: u32) {
        let Some(idx) = self
            .surfaces
            .iter()
            .position(|s| s.layer.wl_surface().id().protocol_id() == surface_id)
        else {
            return;
        };
        let s = &mut self.surfaces[idx];
        s.awaiting_frame = false;
        s.committed_at = None;
        if !s.pending_damage.is_empty() && !self.asleep {
            let pending: Vec<Rect> = s.pending_damage.clone();
            Self::commit_surface_canvas(
                &mut self.pool,
                &self.qh,
                s,
                &pending,
                self.retry_delay,
                Instant::now(),
            );
        }
    }

    /// Retry frames whose callbacks never arrived (GPU stall), at most once
    /// per `retry_delay`.
    pub fn retry_stalled_frames(&mut self) {
        if self.asleep {
            return;
        }
        let now = Instant::now();
        for s in &mut self.surfaces {
            if s.awaiting_frame
                && !s.pending_damage.is_empty()
                && s.committed_at
                    .map_or(true, |t| now.duration_since(t) >= self.retry_delay)
            {
                let pending: Vec<Rect> = s.pending_damage.clone();
                Self::commit_surface_canvas(
                    &mut self.pool,
                    &self.qh,
                    s,
                    &pending,
                    self.retry_delay,
                    now,
                );
            }
        }
    }
}
