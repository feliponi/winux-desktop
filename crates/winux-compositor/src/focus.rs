//! What can have the keyboard focus.

use std::borrow::Cow;

use smithay::{
    backend::input::{InputTime, KeyState},
    desktop::{PopupKind, Window, WindowSurface},
    input::{
        Seat,
        keyboard::{KeyboardTarget, KeysymHandle, ModifiersState},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Serial},
    wayland::seat::WaylandFocus,
    xwayland::X11Surface,
};

use crate::state::Winux;

/// X11 windows are separate because the X server must be told about focus as well.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyboardFocus {
    Wayland(WlSurface),
    X11(Box<X11Surface>),
}

impl KeyboardFocus {
    pub fn window(window: &Window) -> Self {
        match window.underlying_surface() {
            WindowSurface::Wayland(toplevel) => Self::Wayland(toplevel.wl_surface().clone()),
            WindowSurface::X11(surface) => Self::X11(Box::new(surface.clone())),
        }
    }

    fn target(&self) -> &dyn KeyboardTarget<Winux> {
        match self {
            Self::Wayland(surface) => surface,
            Self::X11(surface) => surface.as_ref(),
        }
    }
}

impl From<PopupKind> for KeyboardFocus {
    fn from(popup: PopupKind) -> Self {
        Self::Wayland(popup.wl_surface().clone())
    }
}

/// Needed by Smithay's menu grabs, which only ever start from Wayland surfaces.
impl From<KeyboardFocus> for WlSurface {
    fn from(focus: KeyboardFocus) -> Self {
        match focus {
            KeyboardFocus::Wayland(surface) => surface,
            KeyboardFocus::X11(_) => unreachable!("X11 windows do not use Wayland menu grabs"),
        }
    }
}

impl IsAlive for KeyboardFocus {
    fn alive(&self) -> bool {
        match self {
            Self::Wayland(surface) => surface.alive(),
            Self::X11(surface) => surface.alive(),
        }
    }
}

impl WaylandFocus for KeyboardFocus {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        match self {
            Self::Wayland(surface) => Some(Cow::Borrowed(surface)),
            Self::X11(surface) => surface.wl_surface().map(Cow::Owned),
        }
    }
}

impl KeyboardTarget<Winux> for KeyboardFocus {
    fn enter(
        &self,
        seat: &Seat<Winux>,
        data: &mut Winux,
        keys: Vec<KeysymHandle<'_>>,
        serial: Serial,
    ) {
        self.target().enter(seat, data, keys, serial);
    }

    fn leave(&self, seat: &Seat<Winux>, data: &mut Winux, serial: Serial) {
        self.target().leave(seat, data, serial);
    }

    fn key(
        &self,
        seat: &Seat<Winux>,
        data: &mut Winux,
        key: KeysymHandle<'_>,
        state: KeyState,
        serial: Serial,
        time: InputTime,
    ) {
        self.target().key(seat, data, key, state, serial, time);
    }

    fn key_repeat(
        &self,
        seat: &Seat<Winux>,
        data: &mut Winux,
        key: KeysymHandle<'_>,
        serial: Serial,
        time: InputTime,
    ) {
        self.target().key_repeat(seat, data, key, serial, time);
    }

    fn modifiers(
        &self,
        seat: &Seat<Winux>,
        data: &mut Winux,
        modifiers: ModifiersState,
        serial: Serial,
    ) {
        self.target().modifiers(seat, data, modifiers, serial);
    }
}
