use smithay::{
    input::pointer::*,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Serial},
};
use winux_wm::{Edges, Rect, WindowId, limit_resize, resize};

use super::forward_other_events;
use crate::state::Winux;

struct ResizeGrab {
    start_data: GrabStartData<Winux>,
    id: WindowId,
    edges: Edges,
    start: Rect,
}

impl Winux {
    /// Maximized windows are not resizable.
    pub fn start_resize(
        &mut self,
        id: WindowId,
        edges: Edges,
        start_data: GrabStartData<Self>,
        serial: Serial,
    ) {
        if self.stack.is_maximized(id) {
            return;
        }
        if let (Some(pointer), Some(start)) = (self.seat.get_pointer(), self.stack.geometry(id)) {
            let grab = ResizeGrab { start_data, id, edges, start };
            pointer.set_grab(self, grab, serial, Focus::Clear);
            self.set_resizing(id, Some((edges, start)));
        }
    }
}

impl PointerGrab<Winux> for ResizeGrab {
    fn motion(
        &mut self,
        data: &mut Winux,
        handle: &mut PointerInnerHandle<'_, Winux>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        let Some(managed) = data.windows.get(&self.id) else {
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        };
        let delta = (event.location - self.start_data.location).to_i32_round::<i32>();
        let (min, max) = managed.size_limits();
        let delta = limit_resize(self.start, self.edges, delta.into(), data.work_area);
        let rect = resize(self.start, self.edges, delta, min, Some(max));
        data.request_geometry(self.id, rect);
    }

    forward_other_events!();

    fn unset(&mut self, data: &mut Winux) {
        data.set_resizing(self.id, None);
    }
}
