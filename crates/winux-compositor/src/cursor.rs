//! The pointer's shape. The backend shows named shapes; pictures supplied by applications are ours.

use std::rc::Rc;

use smithay::{
    backend::renderer::{
        element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
        gles::GlesRenderer,
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Point},
    wayland::compositor::with_states,
};

use crate::{backend::Backend, pointer_theme::Picture, render::SceneElement, state::Winux};

pub enum Pointer {
    Surface(WlSurface, Point<i32, Logical>),
    Named(Rc<Picture>, Point<f64, Logical>),
}

impl Winux {
    pub fn set_cursor(&mut self, cursor: CursorImageStatus) {
        if self.cursor == cursor {
            return;
        }
        match &cursor {
            CursorImageStatus::Named(icon) => tracing::debug!("cursor={}", icon.name()),
            CursorImageStatus::Surface(_) => tracing::debug!("cursor=picture"),
            CursorImageStatus::Hidden => tracing::debug!("cursor=hidden"),
        }
        self.backend.show_cursor(&cursor);
        self.cursor = cursor;
        self.queue_redraw();
    }

    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        self.set_cursor(CursorImageStatus::Named(icon));
    }

    /// What we have to draw as pointer, and where. Nothing if the host does it.
    pub fn pointer(&mut self) -> Option<Pointer> {
        if let Some((surface, location)) = self.cursor_picture() {
            return Some(Pointer::Surface(surface, location));
        }
        let CursorImageStatus::Named(icon) = self.cursor else { return None };
        let Backend::Hardware(hardware) = &mut self.backend else { return None };
        let location = self.seat.get_pointer()?.current_location();
        Some(Pointer::Named(hardware.pointer_theme.picture(icon)?, location))
    }

    /// The picture of an application and where it belongs, if one was supplied.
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

impl Pointer {
    /// For a screen that begins at `origin`.
    pub fn elements(
        &self,
        origin: Point<i32, Logical>,
        scale: f64,
        renderer: &mut GlesRenderer,
    ) -> Vec<SceneElement> {
        match self {
            Self::Surface(surface, location) => {
                let location = (*location - origin).to_physical_precise_round::<_, i32>(scale);
                let drawn: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        location,
                        scale,
                        1.0,
                        Kind::Cursor,
                    );
                drawn.into_iter().map(Into::into).collect()
            }
            Self::Named(picture, location) => {
                let location = *location - origin.to_f64();
                picture.element(location, scale, renderer).map(Into::into).into_iter().collect()
            }
        }
    }
}
