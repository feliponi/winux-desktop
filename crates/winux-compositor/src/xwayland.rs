//! Support for X11 applications through Xwayland.

use std::{os::fd::OwnedFd, process::Stdio};

use smithay::{
    desktop::Window,
    input::pointer::GrabStartData,
    utils::{Logical, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::CompositorHandler,
        selection::{
            SelectionTarget,
            data_device::{
                clear_data_device_selection, current_data_device_selection_userdata,
                request_data_device_client_selection, set_data_device_selection,
            },
        },
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler,
        xwm::{MwmDecorationsHint, Reorder, ResizeEdge, WmWindowProperty, WmWindowType, XwmId},
    },
};
use winux_wm::{Edges, Rect, WindowId};

use crate::{focus::KeyboardFocus, state::Winux};

impl Winux {
    /// Starts Xwayland. Without it the session continues with Wayland applications only.
    pub fn start_xwayland(&mut self) {
        if let Err(err) = self.try_start_xwayland() {
            self.xwayland_unavailable(&err.to_string());
        }
    }

    fn try_start_xwayland(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let (xwayland, client) = XWayland::spawn(
            &self.display_handle,
            None,
            std::iter::empty::<(String, String)>(),
            std::iter::empty::<String>(),
            true,
            Stdio::null(),
            Stdio::null(),
            |_| (),
        )?;
        self.loop_handle.insert_source(xwayland, move |event, _, state| match event {
            XWaylandEvent::Ready { x11_socket, display_number } => {
                state.client_compositor_state(&client).set_client_scale(1.0);
                let dh = state.display_handle.clone();
                match X11Wm::start_wm(state.loop_handle.clone(), &dh, x11_socket, client.clone()) {
                    Ok(xwm) => {
                        tracing::info!("xwayland ready display=:{display_number}");
                        state.xwm = Some(xwm);
                        state.x11_display = Some(display_number);
                        state.run_startup_command();
                    }
                    Err(err) => state.xwayland_unavailable(&err.to_string()),
                }
            }
            XWaylandEvent::Error => state.xwayland_unavailable("it exited while starting"),
        })?;
        Ok(())
    }

    fn xwayland_unavailable(&mut self, reason: &str) {
        tracing::warn!("xwayland unavailable: {reason}");
        // `xwm` stays: requests that the dead server had already sent may still ask for it.
        self.x11_display = None;
        self.run_startup_command();
    }

    /// The X11 window manager, while Xwayland is running.
    pub fn running_xwm(&mut self) -> Option<&mut X11Wm> {
        self.xwm.as_mut().filter(|_| self.x11_display.is_some())
    }

    fn id_for_x11(&self, surface: &X11Surface) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, managed)| managed.window.x11_surface() == Some(surface))
            .map(|(&id, _)| id)
    }

    /// Tells the X server the stacking order; it decides by it which window gets a click.
    pub fn sync_x11_stacking(&mut self) {
        let order: Vec<X11Surface> =
            self.space.elements().filter_map(|window| window.x11_surface().cloned()).collect();
        let Some(xwm) = self.running_xwm() else { return };
        if let Err(err) = xwm.update_stacking_order_upwards(order.iter()) {
            tracing::warn!(%err, "could not update X11 stacking order");
        }
    }
}

impl XWaylandShellHandler for Winux {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }
}

impl XwmHandler for Winux {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        self.xwm.as_mut().expect("set before Xwayland can send anything, and never cleared")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}
    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Err(err) = surface.set_mapped(true) {
            tracing::warn!(%err, "could not show X11 window");
            return;
        }
        if self.id_for_x11(&surface).is_none() {
            let (maximized, fullscreen) = (surface.is_maximized(), surface.is_fullscreen());
            self.add_window(Window::new_x11_window(surface), maximized, fullscreen);
        }
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        // Menus and tooltips position themselves and are never managed.
        let location = surface.geometry().loc;
        let window = Window::new_x11_window(surface);
        self.space.map_element(window.clone(), location, false);
        self.x11_popups.push(window);
        self.sync_x11_stacking();
        self.queue_redraw();
    }

    fn unmapped_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.forget_x11(&surface);
        if !surface.is_override_redirect()
            && let Err(err) = surface.set_mapped(false)
        {
            tracing::debug!(%err, "could not hide X11 window");
        }
    }

    fn destroyed_window(&mut self, _xwm: XwmId, surface: X11Surface) {
        self.forget_x11(&surface);
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        let mut wanted = surface.last_configure();
        wanted.size.w = w.map_or(wanted.size.w, |w| w as i32);
        wanted.size.h = h.map_or(wanted.size.h, |h| h as i32);
        match self.id_for_x11(&surface) {
            // A managed window may choose its size but not its position, and neither if it fills the screen.
            Some(id) => {
                if let Some(rect) = self.stack.geometry(id)
                    && !self.has_fixed_size(id)
                {
                    let h = wanted.size.h.saturating_add(self.stack.title_bar_height(id));
                    let rect = Rect { w: wanted.size.w, h, ..rect };
                    self.stack.set_geometry(id, rect);
                }
                // The protocol requires an answer even when nothing changed.
                if let Some(rect) = self.stack.content(id) {
                    configure(&surface, rect);
                }
                self.sync_layout();
            }
            None => {
                wanted.loc.x = x.unwrap_or(wanted.loc.x);
                wanted.loc.y = y.unwrap_or(wanted.loc.y);
                if let Err(err) = surface.configure(wanted) {
                    tracing::debug!(%err, "could not configure X11 window");
                }
            }
        }
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<u32>,
    ) {
        if let Some(popup) =
            self.x11_popups.iter().find(|popup| popup.x11_surface() == Some(&surface))
        {
            self.space.relocate_element(popup, geometry.loc);
            self.queue_redraw();
        }
    }

    fn property_notify(&mut self, _xwm: XwmId, surface: X11Surface, property: WmWindowProperty) {
        match property {
            WmWindowProperty::Class => {
                if let Some(id) = self.id_for_x11(&surface)
                    && let Some(managed) = self.windows.get_mut(&id)
                {
                    managed.app_id = crate::windows::cleaned(surface.class());
                    self.sync_taskbars();
                    self.sync_title_bars();
                }
            }
            WmWindowProperty::Title => {
                self.sync_taskbars();
                self.sync_title_bars();
            }
            WmWindowProperty::MotifHints | WmWindowProperty::WindowType => {
                if let Some(id) = self.id_for_x11(&surface) {
                    self.update_title_bar(id);
                }
            }
            _ => {}
        }
    }

    /// X11 has no tokens. Honest applications give the time of the input that caused the request,
    /// or none if there was no input.
    fn active_window_request(
        &mut self,
        _xwm: XwmId,
        surface: X11Surface,
        timestamp: u32,
        _currently_active_window: Option<X11Surface>,
    ) {
        if let Some(id) = self.id_for_x11(&surface).filter(|_| timestamp != 0) {
            self.activate_window(id);
        }
    }

    fn maximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface).filter(|&id| !self.stack.is_maximized(id)) {
            self.toggle_maximize(id);
        }
    }

    fn unmaximize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface).filter(|&id| self.stack.is_maximized(id)) {
            self.toggle_maximize(id);
        }
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface) {
            self.set_fullscreen(id, true);
        }
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface) {
            self.set_fullscreen(id, false);
        }
    }

    fn minimize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface) {
            self.stack.minimize(id);
            self.sync_layout();
        }
    }

    fn unminimize_request(&mut self, _xwm: XwmId, surface: X11Surface) {
        if let Some(id) = self.id_for_x11(&surface) {
            self.activate_window(id);
        }
    }

    fn resize_request(&mut self, _xwm: XwmId, surface: X11Surface, _button: u32, edge: ResizeEdge) {
        use ResizeEdge::*;
        let edges = Edges {
            left: matches!(edge, Left | TopLeft | BottomLeft),
            right: matches!(edge, Right | TopRight | BottomRight),
            top: matches!(edge, Top | TopLeft | TopRight),
            bottom: matches!(edge, Bottom | BottomLeft | BottomRight),
        };
        if let Some((id, start)) = self.pressed_x11(&surface) {
            self.start_resize(id, edges, start, SERIAL_COUNTER.next_serial());
        }
    }

    fn move_request(&mut self, _xwm: XwmId, surface: X11Surface, _button: u32) {
        if let Some((id, start)) = self.pressed_x11(&surface) {
            self.start_move(id, start, SERIAL_COUNTER.next_serial());
        }
    }

    /// X11 has no focus rule for the clipboard, so only let the focused application read it.
    fn allow_selection_access(&mut self, _xwm: XwmId, _selection: SelectionTarget) -> bool {
        self.seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.current_focus())
            .is_some_and(|focus| matches!(focus, KeyboardFocus::X11(_)))
    }

    fn send_selection(
        &mut self,
        _xwm: XwmId,
        selection: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
    ) {
        if selection == SelectionTarget::Clipboard
            && let Err(err) = request_data_device_client_selection(&self.seat, mime_type, fd)
        {
            tracing::warn!(%err, "could not pass the clipboard to an X11 application");
        }
    }

    fn new_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_types: Vec<String>) {
        if selection == SelectionTarget::Clipboard {
            set_data_device_selection(&self.display_handle, &self.seat, mime_types, ());
        }
    }

    fn cleared_selection(&mut self, _xwm: XwmId, selection: SelectionTarget) {
        if selection == SelectionTarget::Clipboard
            && current_data_device_selection_userdata(&self.seat).is_some()
        {
            clear_data_device_selection(&self.display_handle, &self.seat);
        }
    }

    fn disconnected(&mut self, _xwm: XwmId) {
        let ids: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, managed)| managed.window.x11_surface().is_some())
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.remove_window(id);
        }
        for popup in std::mem::take(&mut self.x11_popups) {
            self.space.unmap_elem(&popup);
        }
        self.xwayland_unavailable("it stopped");
    }
}

impl Winux {
    /// The press that began on this window, if a button is still down. Without one there is nothing
    /// to end a drag, and a press on another window must not be taken over.
    fn pressed_x11(&self, surface: &X11Surface) -> Option<(WindowId, GrabStartData<Self>)> {
        let start = self.seat.get_pointer()?.grab_start_data()?;
        let (focus, _) = start.focus.as_ref()?;
        if surface.wl_surface().as_ref() != Some(focus) {
            return None;
        }
        Some((self.id_for_x11(surface)?, start))
    }

    fn forget_x11(&mut self, surface: &X11Surface) {
        if let Some(id) = self.id_for_x11(surface) {
            self.remove_window(id);
        }
        if let Some(index) =
            self.x11_popups.iter().position(|popup| popup.x11_surface() == Some(surface))
        {
            self.space.unmap_elem(&self.x11_popups.remove(index));
            self.queue_redraw();
        }
    }
}

/// X11 applications expect a title bar from the desktop unless they say otherwise.
pub fn wants_title_bar(surface: &X11Surface) -> bool {
    use WmWindowType::*;
    matches!(surface.window_type(), None | Some(Normal | Dialog | Utility))
        && surface.motif_hints().decorations.is_none_or(|parts| {
            // With `ALL`, the other parts are those to leave out.
            parts.contains(MwmDecorationsHint::ALL) != parts.contains(MwmDecorationsHint::TITLE)
        })
}

pub fn configure(surface: &X11Surface, rect: Rect) {
    let rect = Rectangle::new((rect.x, rect.y).into(), (rect.w, rect.h).into());
    if let Err(err) = surface.configure(rect) {
        tracing::debug!(%err, "could not configure X11 window");
    }
}
