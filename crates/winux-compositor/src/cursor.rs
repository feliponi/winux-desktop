//! The pointer's shape. The host draws named shapes; pictures supplied by applications are ours.

use smithay::{
    backend::renderer::{
        element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
        gles::GlesRenderer,
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::{wayland_server::protocol::wl_surface::WlSurface, winit::cursor::Cursor},
    utils::{IsAlive, Logical, Point},
    wayland::compositor::with_states,
};

use crate::state::Winux;

impl Winux {
    pub fn set_cursor(&mut self, cursor: CursorImageStatus) {
        if self.cursor == cursor {
            return;
        }
        match &cursor {
            CursorImageStatus::Named(icon) => {
                tracing::debug!("cursor={}", icon.name());
                self.backend.window().set_cursor(Cursor::Icon(*icon));
            }
            CursorImageStatus::Surface(_) => tracing::debug!("cursor=picture"),
            CursorImageStatus::Hidden => tracing::debug!("cursor=hidden"),
        }
        let host_draws = matches!(cursor, CursorImageStatus::Named(_));
        self.backend.window().set_cursor_visible(host_draws);
        self.cursor = cursor;
        self.queue_redraw();
    }

    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        self.set_cursor(CursorImageStatus::Named(icon));
    }

    /// The picture to draw as pointer and where, if the application supplied one.
    pub fn cursor_picture(&self) -> Option<(WlSurface, Point<i32, Logical>)> {
        let CursorImageStatus::Surface(surface) = &self.cursor else { return None };
        if !surface.alive() {
            return None;
        }
        let hotspot = with_states(surface, |states| {
            states.data_map.get::<CursorImageSurfaceData>().map(|data| data.lock().unwrap().hotspot)
        })?;
        let pointer = self.seat.get_pointer()?.current_location();
        Some((surface.clone(), pointer.to_i32_round() - hotspot))
    }

    /// Goes back to the normal pointer once the application that supplied the picture is gone.
    pub fn check_cursor(&mut self) {
        if matches!(&self.cursor, CursorImageStatus::Surface(surface) if !surface.alive()) {
            self.set_cursor_icon(CursorIcon::Default);
        }
    }
}

pub fn elements(
    (surface, location): &(WlSurface, Point<i32, Logical>),
    scale: f64,
    renderer: &mut GlesRenderer,
) -> Vec<WaylandSurfaceRenderElement<GlesRenderer>> {
    let location = location.to_physical_precise_round::<_, i32>(scale);
    render_elements_from_surface_tree(renderer, surface, location, scale, 1.0, Kind::Cursor)
}
