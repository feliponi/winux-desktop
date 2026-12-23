//! What the screens are drawn on.

use smithay::{
    backend::renderer::gles::GlesRenderer,
    input::pointer::CursorImageStatus,
    utils::{Physical, Size},
};

use crate::{hardware::Hardware, render::SceneElement, winit::HostWindow};

pub enum Backend {
    /// A window of another desktop.
    Window(Box<HostWindow>),
    /// The computer's own screen, without a desktop around us.
    Hardware(Box<Hardware>),
}

impl Backend {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        match self {
            Self::Window(window) => window.renderer(),
            Self::Hardware(hardware) => hardware.renderer(),
        }
    }

    /// All screens together.
    pub fn size(&self) -> Size<i32, Physical> {
        match self {
            Self::Window(window) => window.size(),
            Self::Hardware(hardware) => hardware.size(),
        }
    }

    /// The host says when to draw. On our own we look at `ready` after every event.
    pub fn request_redraw(&self) {
        if let Self::Window(window) = self {
            window.request_redraw();
        }
    }

    /// Whether we decide when to draw, and the last frame has reached the screen.
    pub fn ready(&self) -> bool {
        matches!(self, Self::Hardware(hardware) if hardware.ready())
    }

    pub fn show_cursor(&self, cursor: &CursorImageStatus) {
        if let Self::Window(window) = self {
            window.show_cursor(cursor);
        }
    }

    /// Draws the damaged parts and returns whether there were any.
    pub fn draw(
        &mut self,
        elements: impl FnOnce(&mut GlesRenderer) -> Vec<SceneElement>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        match self {
            Self::Window(window) => window.draw(elements),
            Self::Hardware(hardware) => hardware.draw(elements),
        }
    }
}
