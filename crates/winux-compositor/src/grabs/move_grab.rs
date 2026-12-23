use smithay::{
    input::pointer::*,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Serial},
};
use winux_wm::{Rect, WindowId, restore_under_pointer};

use super::forward_other_events;
use crate::state::Winux;

/// Pointer travel before a maximized window is torn off.
const TEAR_OFF_DISTANCE: f64 = 8.0;

struct MoveGrab {
    start_data: GrabStartData<Winux>,
    id: WindowId,
    start: Rect,
}

impl Winux {
    pub fn start_move(&mut self, id: WindowId, start_data: GrabStartData<Self>, serial: Serial) {
        if self.stack.is_fullscreen(id) {
            return;
        }
        if let (Some(pointer), Some(start)) = (self.seat.get_pointer(), self.stack.geometry(id)) {
            pointer.set_grab(self, MoveGrab { start_data, id, start }, serial, Focus::Clear);
            self.set_cursor_icon(CursorIcon::Move);
        }
    }
}

impl PointerGrab<Winux> for MoveGrab {
    fn motion(
        &mut self,
        data: &mut Winux,
        handle: &mut PointerInnerHandle<'_, Winux>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        let Some(current) = data.stack.geometry(self.id) else {
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        };
        if data.stack.is_fullscreen(self.id) {
            // It went fullscreen during the drag. Its normal geometry must stay as it was.
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        }

        let delta = event.location - self.start_data.location;
        if data.stack.is_maximized(self.id) {
            if delta.x.hypot(delta.y) < TEAR_OFF_DISTANCE {
                return;
            }
            data.toggle_maximize(self.id);
            if let Some(normal) = data.stack.geometry(self.id) {
                let pointer = event.location.to_i32_round();
                self.start =
                    restore_under_pointer(current, (normal.w, normal.h), (pointer.x, pointer.y));
                self.start_data.location = event.location;
                data.stack.set_geometry(self.id, self.start);
            }
        } else {
            let delta = delta.to_i32_round::<i32>();
            let moved = Rect { x: self.start.x + delta.x, y: self.start.y + delta.y, ..current };
            let pointer = event.location.to_i32_floor();
            let area = data.stack.screen_at((pointer.x, pointer.y)).work_area;
            data.stack.set_geometry(self.id, moved.keep_reachable(area));
        }
        data.sync_layout();
    }

    forward_other_events!();

    fn unset(&mut self, data: &mut Winux) {
        data.set_cursor_icon(CursorIcon::Default);
        // The application under the pointer chooses the shape again.
        data.sync_layout();
    }
}
