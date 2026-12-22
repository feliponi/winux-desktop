//! Applies window management decisions from `winux-wm` to Wayland windows.

use smithay::{
    backend::input::InputTime,
    desktop::{Window, WindowSurface, layer_map_for_output},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, SERIAL_COUNTER, Size},
    wayland::{compositor::with_states, seat::WaylandFocus, shell::xdg::SurfaceCachedState},
};
use winux_wm::{Edges, Rect, WindowId};

use crate::{
    focus::KeyboardFocus,
    handlers::{
        compositor::has_buffer,
        xdg_shell::{app_id, title},
    },
    state::Winux,
    xwayland,
};

/// A window whose application has not drawn anything yet.
pub struct Unmapped {
    pub window: Window,
    maximize: bool,
}

impl Unmapped {
    pub fn new(window: Window) -> Self {
        Self { window, maximize: false }
    }

    /// Records a request made before the window is shown, so its first frame has the right size.
    pub fn set_maximized(&mut self, maximize: bool, area: Rect) {
        self.maximize = maximize;
        if let Some(toplevel) = self.window.toplevel() {
            toplevel.with_pending_state(|state| {
                if maximize {
                    state.states.set(xdg_toplevel::State::Maximized);
                    state.size = Some((area.w, area.h).into());
                } else {
                    state.states.unset(xdg_toplevel::State::Maximized);
                    state.size = None;
                }
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_configure();
            }
        }
    }
}

pub struct Managed {
    pub window: Window,
    /// Kept here because the toplevel forgets it when the application hides its window.
    pub app_id: String,
    /// Size we asked for when not maximized; `None` lets the application choose.
    size_request: Option<(i32, i32)>,
    /// Edges being dragged and the geometry at the start. Kept after the drag until the
    /// application has drawn its final size, because the fixed edges must not move.
    resize: Option<(Edges, Rect)>,
    resizing: bool,
}

impl Managed {
    pub fn title(&self) -> String {
        match self.window.underlying_surface() {
            WindowSurface::Wayland(toplevel) => title(toplevel),
            WindowSurface::X11(surface) => surface.title(),
        }
    }

    pub fn close(&self) {
        match self.window.underlying_surface() {
            WindowSurface::Wayland(toplevel) => toplevel.send_close(),
            WindowSurface::X11(surface) => {
                if let Err(err) = surface.close() {
                    tracing::warn!(%err, "could not close X11 window");
                }
            }
        }
    }

    /// Smallest and largest size the application accepts.
    pub fn size_limits(&self) -> ((i32, i32), (i32, i32)) {
        if let Some(surface) = self.window.x11_surface() {
            let min = surface.min_size().map_or((1, 1), Into::into);
            return (min, surface.max_size().map_or((i32::MAX, i32::MAX), Into::into));
        }
        let Some(toplevel) = self.window.toplevel() else { return ((1, 1), (i32::MAX, i32::MAX)) };
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut guard = states.cached_state.get::<SurfaceCachedState>();
            let limits = guard.current();
            (limits.min_size, limits.max_size)
        });
        let unlimited = |value| if value == 0 { i32::MAX } else { value };
        ((min.w, min.h), (unlimited(max.w), unlimited(max.h)))
    }

    fn configure(&self, rect: Rect, maximized: bool, activated: bool) {
        self.window.set_activated(activated);
        if let Some(surface) = self.window.x11_surface() {
            if let Err(err) =
                surface.set_hidden(false).and_then(|()| surface.set_maximized(maximized))
            {
                tracing::debug!(%err, "could not update X11 window state");
            }
            let last = surface.last_configure();
            if (last.loc.x, last.loc.y, last.size.w, last.size.h)
                != (rect.x, rect.y, rect.w, rect.h)
            {
                xwayland::configure(surface, rect);
            }
            return;
        }
        let Some(toplevel) = self.window.toplevel() else { return };
        toplevel.with_pending_state(|state| {
            for (flag, enabled) in [
                (xdg_toplevel::State::Maximized, maximized),
                (xdg_toplevel::State::Resizing, self.resizing),
            ] {
                if enabled {
                    state.states.set(flag);
                } else {
                    state.states.unset(flag);
                }
            }
            let size = if maximized { Some((rect.w, rect.h)) } else { self.size_request };
            state.size = size.map(Size::from);
        });
        toplevel.send_pending_configure();
    }

    /// Whether the current contents were drawn for the size we last asked for.
    fn answers_last_request(&self) -> bool {
        self.window.toplevel().is_none_or(|toplevel| {
            toplevel.with_committed_state(|state| {
                state.is_some_and(|state| {
                    !state.states.contains(xdg_toplevel::State::Maximized)
                        && state.size == self.size_request.map(Size::from)
                })
            })
        })
    }
}

impl Winux {
    pub fn id_for_surface(&self, surface: &WlSurface) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, managed)| managed.window.wl_surface().as_deref() == Some(surface))
            .map(|(&id, _)| id)
    }

    pub fn window_under(&self, location: Point<f64, Logical>) -> Option<WindowId> {
        let (window, _) = self.space.element_under(location)?;
        self.windows.iter().find(|(_, managed)| managed.window == *window).map(|(&id, _)| id)
    }

    pub fn map_window(&mut self, unmapped: Unmapped) {
        let Unmapped { window, maximize } = unmapped;
        self.add_window(window, maximize);
    }

    /// Takes charge of a window that is ready to be shown.
    pub fn add_window(&mut self, window: Window, maximize: bool) {
        let (app_id, kind) = match window.x11_surface() {
            Some(surface) => (surface.class(), " x11"),
            None => (app_id(&window), ""),
        };
        tracing::info!("window mapped app_id={app_id}{kind}");
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;

        let size = if maximize {
            // The application only knows its maximized size, so choose one to restore to.
            (self.work_area.w * 2 / 3, self.work_area.h * 2 / 3)
        } else {
            window.geometry().size.into()
        };
        self.stack.add(id, size);
        self.clicked_layer = None;
        let managed = Managed { window, app_id, size_request: None, resize: None, resizing: false };
        self.windows.insert(id, managed);
        if maximize {
            self.toggle_maximize(id);
        }
        self.sync_layout();
        #[cfg(feature = "test-input")]
        self.start_script();
    }

    pub fn remove_window(&mut self, id: WindowId) -> Option<Window> {
        let managed = self.windows.remove(&id)?;
        tracing::info!("window closed app_id={}", managed.app_id);
        self.stack.remove(id);
        self.space.unmap_elem(&managed.window);
        self.sync_layout();
        Some(managed.window)
    }

    pub fn toggle_maximize(&mut self, id: WindowId) {
        let Some(rect) = self.stack.toggle_maximize(id) else { return };
        if let Some(managed) = self.windows.get_mut(&id)
            && !self.stack.is_maximized(id)
        {
            managed.size_request = Some((rect.w, rect.h));
            managed.resize = None;
        }
        self.sync_layout();
    }

    pub fn set_resizing(&mut self, id: WindowId, resize: Option<(Edges, Rect)>) {
        if let Some(managed) = self.windows.get_mut(&id) {
            managed.resizing = resize.is_some();
            if resize.is_some() {
                managed.resize = resize;
            }
            self.sync_layout();
        }
    }

    /// Asks a window for a new size. The geometry of a Wayland window changes once it has drawn that
    /// size; X11 windows have to accept it.
    pub fn request_geometry(&mut self, id: WindowId, rect: Rect) {
        if let Some(managed) = self.windows.get_mut(&id) {
            if managed.window.x11_surface().is_some() {
                self.stack.set_geometry(id, rect);
            } else {
                managed.size_request = Some((rect.w, rect.h));
            }
            self.sync_layout();
        }
    }

    /// Follows the size an application actually drew.
    pub fn window_committed(&mut self, id: WindowId) {
        let Some(managed) = self.windows.get_mut(&id) else { return };
        // The size of an X11 window is set by us, not by what it draws.
        let Some(toplevel) = managed.window.toplevel() else { return };
        if !has_buffer(toplevel.wl_surface()) {
            // The application hid its window but may show it again.
            if let Some(window) = self.remove_window(id) {
                self.unmapped.push(Unmapped::new(window));
            }
            return;
        }
        let Some(before) = self.stack.geometry(id).filter(|_| !self.stack.is_maximized(id)) else {
            return;
        };
        let answered = managed.answers_last_request();
        if !answered && managed.resize.is_none() {
            return;
        }
        let size = managed.window.geometry().size;
        let mut rect = Rect { w: size.w, h: size.h, ..before };
        if let Some((edges, start)) = managed.resize {
            if edges.left {
                rect.x = start.x + start.w - rect.w;
            }
            if edges.top {
                rect.y = start.y + start.h - rect.h;
            }
            if answered && !managed.resizing {
                managed.resize = None;
            }
        }
        if rect != before {
            self.stack.set_geometry(id, rect);
            self.sync_layout();
        }
    }

    /// Recomputes the space that panels leave to windows.
    pub fn update_work_area(&mut self) {
        let zone = layer_map_for_output(&self.output).non_exclusive_zone();
        let area = Rect::new(zone.loc.x, zone.loc.y, zone.size.w, zone.size.h);
        if area != self.work_area {
            tracing::info!("work_area={},{},{},{}", area.x, area.y, area.w, area.h);
            self.work_area = area;
            self.stack.set_work_area(area);
            self.sync_layout();
        }
    }

    /// Makes `space`, window states and keyboard focus match the window stack.
    ///
    /// Safe to call from a pointer grab: anything that needs the pointer is deferred.
    pub fn sync_layout(&mut self) {
        let visible = self.stack.visible();
        let focused = self.stack.focused();
        for (id, managed) in &self.windows {
            if !visible.contains(id) {
                managed.window.set_activated(false);
                if let Some(toplevel) = managed.window.toplevel() {
                    toplevel.send_pending_configure();
                }
                if let Some(surface) = managed.window.x11_surface() {
                    let _ = surface.set_hidden(true);
                }
                self.space.unmap_elem(&managed.window);
            }
        }
        for id in visible {
            let (Some(managed), Some(rect)) = (self.windows.get(&id), self.stack.geometry(id))
            else {
                continue;
            };
            managed.configure(rect, self.stack.is_maximized(id), focused == Some(id));
            self.space.map_element(managed.window.clone(), (rect.x, rect.y), false);
        }

        for popup in &self.x11_popups {
            self.space.raise_element(popup, false);
        }
        self.sync_x11_stacking();
        self.sync_keyboard_focus();
        self.sync_taskbars();
        self.loop_handle.insert_idle(Self::refresh_pointer_focus);
        self.queue_redraw();
    }

    /// Gives the keyboard to the panel that wants it, or else to the focused window.
    pub fn sync_keyboard_focus(&mut self) {
        let focus = match self.keyboard_layer() {
            Some(layer) => Some(KeyboardFocus::Wayland(layer.wl_surface().clone())),
            None => self
                .stack
                .focused()
                .and_then(|id| self.windows.get(&id))
                .map(|managed| KeyboardFocus::window(&managed.window)),
        };
        if let Some(keyboard) = self.seat.get_keyboard()
            && keyboard.current_focus() != focus
        {
            keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        }
    }

    /// Points the pointer at whatever is under it now, after windows moved without it.
    fn refresh_pointer_focus(&mut self) {
        let Some(pointer) = self.seat.get_pointer().filter(|pointer| !pointer.is_grabbed()) else {
            return;
        };
        let location = pointer.current_location();
        let under = self.surface_under(location);
        if pointer.current_focus() != under.map(|(surface, _)| surface) {
            self.on_pointer_motion(location, InputTime::now());
        }
    }
}
