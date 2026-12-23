//! What the screens are drawn on.

use smithay::{backend::renderer::gles::GlesRenderer, input::pointer::CursorImageStatus};

use crate::{hardware::Hardware, winit::HostWindow};

pub enum Backend {
    /// A window of another desktop.
    Window(Box<HostWindow>),
    /// The computer's own screens, without a desktop around us.
    Hardware(Box<Hardware>),
}

impl Backend {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        match self {
            Self::Window(window) => window.renderer(),
            Self::Hardware(hardware) => hardware.renderer(),
        }
    }

    /// The host says when to draw. On our own we look after every event.
    pub fn request_redraw(&self) {
        if let Self::Window(window) = self {
            window.request_redraw();
        }
    }

    pub fn show_cursor(&self, cursor: &CursorImageStatus) {
        if let Self::Window(window) = self {
            window.show_cursor(cursor);
        }
    }
}
