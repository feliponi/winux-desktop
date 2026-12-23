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
    /// Maximized and fullscreen windows are not resizable.
    pub fn start_resize(
        &mut self,
        id: WindowId,
        edges: Edges,
        start_data: GrabStartData<Self>,
        serial: Serial,
    ) {
        if self.stack.is_maximized(id) || self.stack.is_fullscreen(id) {
            return;
        }
        if let (Some(pointer), Some(start)) = (self.seat.get_pointer(), self.stack.geometry(id)) {
            let grab = ResizeGrab { start_data, id, edges, start };
            pointer.set_grab(self, grab, serial, Focus::Clear);
            self.set_resizing(id, Some((edges, start)));
            self.set_cursor_icon(resize_icon(edges));
        }
    }
}

pub fn resize_icon(edges: Edges) -> CursorIcon {
    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) | (_, true, _, true) => CursorIcon::NwseResize,
        (_, true, true, _) | (true, _, _, true) => CursorIcon::NeswResize,
        (true, ..) | (_, true, ..) => CursorIcon::EwResize,
        _ => CursorIcon::NsResize,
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
        let (mut min, mut max) = managed.size_limits();
        let bar = data.stack.title_bar_height(self.id);
        min.1 = min.1.saturating_add(bar);
        max.1 = max.1.saturating_add(bar);
        let area = data.stack.screen_of(self.id).unwrap_or_default().work_area;
        let delta = limit_resize(self.start, self.edges, delta.into(), area);
        let rect = resize(self.start, self.edges, delta, min, Some(max));
        data.request_geometry(self.id, rect);
    }

    forward_other_events!();

    fn unset(&mut self, data: &mut Winux) {
        data.set_cursor_icon(CursorIcon::Default);
        data.set_resizing(self.id, None);
    }
}
