//! Application windows and their popups.

use smithay::{
    backend::input::InputTime,
    desktop::{
        PopupGrab, PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, Window,
        find_popup_root_surface, get_popup_toplevel_coords,
    },
    input::pointer::{Focus, GrabStartData},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
        wayland_server::{
            Resource,
            protocol::{wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::{Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        compositor::with_states,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};

use winux_wm::{Edges, WindowId};

use crate::{focus::KeyboardFocus, state::Winux, windows::Unmapped};

/// A menu whose application asked for all input until it closes.
pub struct Menu {
    pub grab: PopupGrab<Winux>,
    serial: Serial,
    /// The window or panel it belongs to.
    pub root: WlSurface,
}

impl XdgShellHandler for Winux {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.unmapped.push(Unmapped::new(Window::new_wayland_window(surface)));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.unmapped.retain(|unmapped| unmapped.window.toplevel() != Some(&surface));
        if let Some(id) = self.id_for_surface(surface.wl_surface()) {
            self.remove_window(id);
        }
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        if let Some(managed) =
            self.id_for_surface(surface.wl_surface()).and_then(|id| self.windows.get_mut(&id))
        {
            managed.app_id = crate::windows::cleaned(app_id(&managed.window));
            self.sync_taskbars();
            self.sync_title_bars();
        }
    }

    fn title_changed(&mut self, _: ToplevelSurface) {
        self.sync_taskbars();
        self.sync_title_bars();
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: WlSeat, serial: Serial) {
        if let Some((id, start)) = self.requested_grab(surface.wl_surface(), serial) {
            self.start_move(id, start, serial);
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: WlSeat,
        serial: Serial,
        edges: ResizeEdge,
    ) {
        if let Some((id, start)) = self.requested_grab(surface.wl_surface(), serial) {
            use ResizeEdge::*;
            let edges = Edges {
                left: matches!(edges, Left | TopLeft | BottomLeft),
                right: matches!(edges, Right | TopRight | BottomRight),
                top: matches!(edges, Top | TopLeft | TopRight),
                bottom: matches!(edges, Bottom | BottomLeft | BottomRight),
            };
            self.start_resize(id, edges, start, serial);
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.maximize_requested(&surface, true);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.maximize_requested(&surface, false);
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<WlOutput>) {
        self.fullscreen_requested(&surface, true);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.fullscreen_requested(&surface, false);
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.id_for_surface(surface.wl_surface()) {
            self.stack.minimize(id);
            self.sync_layout();
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        if let Err(err) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!(%err, "could not track popup");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        self.unconstrain_layer_popup(&surface);
        surface.send_repositioned(token);
    }

    fn popup_destroyed(&mut self, _surface: PopupSurface) {
        // The popup is still registered at this point.
        self.loop_handle.insert_idle(Self::menu_closed);
    }

    fn grab(&mut self, surface: PopupSurface, _seat: WlSeat, serial: Serial) {
        let kind = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&kind) else { return };
        if self.id_for_surface(&root).is_none() && self.layer_for_surface(&root).is_none() {
            return;
        }
        let seat = self.seat.clone();
        let Ok(mut grab) =
            self.popups.grab_popup(KeyboardFocus::Wayland(root.clone()), kind, &seat, serial)
        else {
            return;
        };
        let (Some(keyboard), Some(pointer)) = (seat.get_keyboard(), seat.get_pointer()) else {
            return;
        };
        // Another grab, such as a window drag, must not be replaced by an unrelated menu.
        let previous = grab.previous_serial().unwrap_or(serial);
        let foreign_keyboard =
            keyboard.is_grabbed() && !keyboard.has_grab(serial) && !keyboard.has_grab(previous);
        let foreign_pointer =
            pointer.is_grabbed() && !pointer.has_grab(serial) && !pointer.has_grab(previous);
        if foreign_keyboard || foreign_pointer {
            grab.ungrab(PopupUngrabStrategy::All);
            return;
        }
        keyboard.set_focus(self, grab.current_grab(), serial);
        keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        self.menu = Some(Menu { grab, serial, root });
    }
}

impl Winux {
    /// Ends the grab of a menu that has closed. The keyboard goes back to the window.
    pub fn menu_closed(&mut self) {
        self.popups.cleanup();
        let Some(menu) = self.menu.take_if(|menu| menu.grab.has_ended()) else { return };
        let serial = SERIAL_COUNTER.next_serial();
        if let Some(keyboard) = self.seat.get_keyboard().filter(|it| it.has_grab(menu.serial)) {
            keyboard.unset_grab(self);
        }
        if let Some(pointer) = self.seat.get_pointer().filter(|it| it.has_grab(menu.serial)) {
            pointer.unset_grab(self, serial, InputTime::now());
        }
        self.clicked_layer = None;
        self.sync_layout();
    }

    fn maximize_requested(&mut self, surface: &ToplevelSurface, maximize: bool) {
        if let Some(id) = self.id_for_surface(surface.wl_surface()) {
            if self.stack.is_maximized(id) != maximize {
                self.toggle_maximize(id);
            }
            // The protocol requires an answer even when nothing changed.
            surface.send_configure();
        } else if let Some(unmapped) =
            self.unmapped.iter_mut().find(|unmapped| unmapped.window.toplevel() == Some(surface))
        {
            unmapped.set_maximized(maximize, self.stack.active_screen());
        }
    }

    fn fullscreen_requested(&mut self, surface: &ToplevelSurface, fullscreen: bool) {
        if let Some(id) = self.id_for_surface(surface.wl_surface()) {
            self.set_fullscreen(id, fullscreen);
            surface.send_configure();
        } else if let Some(unmapped) =
            self.unmapped.iter_mut().find(|unmapped| unmapped.window.toplevel() == Some(surface))
        {
            unmapped.set_fullscreen(fullscreen, self.stack.active_screen());
        }
    }

    /// Checks that a client asking to move or resize a window has the pointer pressed on it.
    fn requested_grab(
        &self,
        surface: &WlSurface,
        serial: Serial,
    ) -> Option<(WindowId, GrabStartData<Self>)> {
        let pointer = self.seat.get_pointer()?;
        let start = pointer.grab_start_data().filter(|_| pointer.has_grab(serial))?;
        let (focus, _) = start.focus.as_ref()?;
        if !focus.id().same_client_as(&surface.id()) {
            return None;
        }
        Some((self.id_for_surface(surface)?, start))
    }

    /// Keeps a popup inside the screen of its window.
    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Some(id) =
            find_popup_root_surface(&kind).ok().and_then(|root| self.id_for_surface(&root))
        else {
            return;
        };
        let (Some(screen), Some(window_geometry)) =
            (self.stack.screen_of(id), self.space.element_geometry(&self.windows[&id].window))
        else {
            return;
        };
        let full = screen.full;
        let mut target = Rectangle::new((full.x, full.y).into(), (full.w, full.h).into());
        // The positioner works relative to the popup's parent.
        target.loc -= get_popup_toplevel_coords(&kind) + window_geometry.loc;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

pub fn title(toplevel: &ToplevelSurface) -> String {
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().unwrap().title.clone())
            .unwrap_or_default()
    })
}

pub fn app_id(window: &Window) -> String {
    let Some(toplevel) = window.toplevel() else { return String::new() };
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|data| data.lock().unwrap().app_id.clone())
            .unwrap_or_default()
    })
}
