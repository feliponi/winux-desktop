//! Applies window management decisions from `winux-wm` to Wayland windows.

use smithay::{
    backend::input::InputTime,
    desktop::{Window, WindowSurface},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, SERIAL_COUNTER, Size},
    wayland::{
        compositor::with_states,
        seat::WaylandFocus,
        shell::xdg::{SurfaceCachedState, ToplevelState},
    },
};
use winux_wm::{Edges, Rect, Screen, TITLE_BAR, WindowId};

use crate::{
    focus::KeyboardFocus,
    handlers::{
        compositor::has_buffer,
        decoration::{wants_title_bar, will_have_title_bar},
        xdg_shell::{app_id, title},
    },
    state::Winux,
    title_bar::TitleBar,
    xwayland,
};

/// A window whose application has not drawn anything yet.
pub struct Unmapped {
    pub window: Window,
    maximize: bool,
    fullscreen: bool,
}

impl Unmapped {
    pub fn new(window: Window) -> Self {
        Self { window, maximize: false, fullscreen: false }
    }

    pub fn set_maximized(&mut self, maximize: bool, screen: Screen) {
        self.maximize = maximize;
        self.configure(screen);
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool, screen: Screen) {
        self.fullscreen = fullscreen;
        self.configure(screen);
    }

    /// Passes on a request made before the window is shown, so its first frame has the right size.
    fn configure(&self, screen: Screen) {
        self.update_size(screen);
        if let Some(toplevel) =
            self.window.toplevel().filter(|toplevel| toplevel.is_initial_configure_sent())
        {
            toplevel.send_configure();
        }
    }

    /// Does not tell the application yet.
    pub fn update_size(&self, screen: Screen) {
        if let Some(toplevel) = self.window.toplevel() {
            let bar = !self.fullscreen && will_have_title_bar(toplevel);
            toplevel.with_pending_state(|state| {
                set_state(state, xdg_toplevel::State::Maximized, self.maximize);
                set_state(state, xdg_toplevel::State::Fullscreen, self.fullscreen);
                let area = if self.fullscreen { screen.full } else { screen.work_area };
                let fixed = self.maximize || self.fullscreen;
                let height = area.h - if bar { TITLE_BAR } else { 0 };
                state.size = fixed.then(|| (area.w, height.max(1)).into());
            });
        }
    }
}

fn set_state(state: &mut ToplevelState, flag: xdg_toplevel::State, enabled: bool) {
    if enabled {
        state.states.set(flag);
    } else {
        state.states.unset(flag);
    }
}

pub struct Managed {
    pub window: Window,
    /// Kept here because the toplevel forgets it when the application hides its window.
    pub app_id: String,
    pub title_bar: TitleBar,
    /// Size we asked for when not maximized; `None` lets the application choose.
    size_request: Option<(i32, i32)>,
    /// Edges being dragged and the geometry at the start. Kept after the drag until the
    /// application has drawn its final size, because the fixed edges must not move.
    resize: Option<(Edges, Rect)>,
    resizing: bool,
}

/// Makes a name given by an application safe to pass on. Wayland cannot send NUL, which X11 allows,
/// and disconnects the receiver of a message above 4 KiB.
pub fn cleaned(mut name: String) -> String {
    const LONGEST: usize = 1024;
    let end = name.find('\0').unwrap_or(name.len()).min(LONGEST);
    name.truncate(name.floor_char_boundary(end));
    name
}

impl Managed {
    pub fn title(&self) -> String {
        match self.window.underlying_surface() {
            WindowSurface::Wayland(toplevel) => cleaned(title(toplevel)),
            WindowSurface::X11(surface) => cleaned(surface.title()),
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

    /// Whether the application only accepts a single size.
    pub fn has_one_size(&self) -> bool {
        let (min, max) = self.size_limits();
        min == max
    }

    /// `rect` is the place for the application, without our title bar.
    fn configure(&self, rect: Rect, maximized: bool, fullscreen: bool, activated: bool) {
        self.window.set_activated(activated);
        if let Some(surface) = self.window.x11_surface() {
            if let Err(err) = surface
                .set_hidden(false)
                .and_then(|()| surface.set_maximized(maximized))
                .and_then(|()| surface.set_fullscreen(fullscreen))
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
            set_state(state, xdg_toplevel::State::Maximized, maximized);
            set_state(state, xdg_toplevel::State::Fullscreen, fullscreen);
            set_state(state, xdg_toplevel::State::Resizing, self.resizing);
            let size =
                if maximized || fullscreen { Some((rect.w, rect.h)) } else { self.size_request };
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
                        && !state.states.contains(xdg_toplevel::State::Fullscreen)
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
        self.window_at(location)?.0
    }

    pub fn id_of(&self, window: &Window) -> Option<WindowId> {
        self.windows.iter().find(|(_, managed)| managed.window == *window).map(|(&id, _)| id)
    }

    pub fn map_window(&mut self, unmapped: Unmapped) {
        let Unmapped { window, maximize, fullscreen } = unmapped;
        self.add_window(window, maximize, fullscreen);
    }

    /// Takes charge of a window that is ready to be shown.
    pub fn add_window(&mut self, window: Window, maximize: bool, fullscreen: bool) {
        let (app_id, kind) = match window.x11_surface() {
            Some(surface) => (cleaned(surface.class()), " x11"),
            None => (cleaned(app_id(&window)), ""),
        };
        tracing::info!("window mapped app_id={app_id}{kind}");
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;

        let size = if maximize || fullscreen {
            // The application only knows its size on the whole screen, so choose one to restore to.
            let area = self.stack.active_screen().work_area;
            (area.w * 2 / 3, area.h * 2 / 3)
        } else {
            window.geometry().size.into()
        };
        let parent = self.parent_of(&window);
        self.stack.add(id, size, parent, wants_title_bar(&window));
        self.clicked_layer = None;
        let managed = Managed {
            window,
            app_id,
            title_bar: TitleBar::default(),
            size_request: None,
            resize: None,
            resizing: false,
        };
        self.windows.insert(id, managed);
        if maximize {
            self.toggle_maximize(id);
        }
        if fullscreen {
            self.set_fullscreen(id, true);
        }
        self.sync_layout();
        #[cfg(feature = "test-input")]
        self.start_script();
    }

    /// The window that a dialog belongs to.
    fn parent_of(&self, window: &Window) -> Option<WindowId> {
        match window.underlying_surface() {
            WindowSurface::Wayland(toplevel) => self.id_for_surface(&toplevel.parent()?),
            WindowSurface::X11(surface) => {
                let parent = surface.is_transient_for()?;
                let is_parent = |window: &Window| {
                    window.x11_surface().is_some_and(|surface| surface.window_id() == parent)
                };
                let (&id, _) =
                    self.windows.iter().find(|(_, managed)| is_parent(&managed.window))?;
                Some(id)
            }
        }
    }

    pub fn remove_window(&mut self, id: WindowId) -> Option<Window> {
        let managed = self.windows.remove(&id)?;
        tracing::info!("window closed app_id={}", managed.app_id);
        self.stack.remove(id);
        self.remove_from_switcher(id);
        self.space.unmap_elem(&managed.window);
        self.sync_layout();
        Some(managed.window)
    }

    pub fn toggle_maximize(&mut self, id: WindowId) {
        self.stack.toggle_maximize(id);
        self.restore_size(id);
    }

    pub fn set_fullscreen(&mut self, id: WindowId, fullscreen: bool) {
        if self.stack.is_fullscreen(id) != fullscreen {
            self.stack.set_fullscreen(id, fullscreen);
            self.restore_size(id);
        }
    }

    /// Whether the window fills the screen, so that its application has no say in the size.
    pub fn has_fixed_size(&self, id: WindowId) -> bool {
        self.stack.is_maximized(id) || self.stack.is_fullscreen(id)
    }

    /// Asks a window that does not fill the screen any more for the size it had before.
    fn restore_size(&mut self, id: WindowId) {
        let Some(rect) = self.stack.content(id) else { return };
        let fixed = self.has_fixed_size(id);
        if let Some(managed) = self.windows.get_mut(&id)
            && !fixed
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

    /// Adds or takes away our title bar, as the application wants it.
    pub fn update_title_bar(&mut self, id: WindowId) {
        let Some(managed) = self.windows.get(&id) else { return };
        if self.stack.set_title_bar(id, wants_title_bar(&managed.window)) {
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
                let height = rect.h - self.stack.title_bar_height(id);
                managed.size_request = Some((rect.w, height.max(1)));
            }
            self.sync_layout();
        }
    }

    /// Follows the size an application actually drew.
    pub fn window_committed(&mut self, id: WindowId) {
        let fixed = self.has_fixed_size(id);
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
        self.update_title_bar(id);
        let Some(managed) = self.windows.get_mut(&id) else { return };
        let Some(before) = self.stack.geometry(id).filter(|_| !fixed) else {
            return;
        };
        let answered = managed.answers_last_request();
        if !answered && managed.resize.is_none() {
            return;
        }
        let size = managed.window.geometry().size;
        let height = size.h.saturating_add(self.stack.title_bar_height(id));
        let mut rect = Rect { w: size.w, h: height, ..before };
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
            let (Some(managed), Some(rect)) = (self.windows.get(&id), self.stack.content(id))
            else {
                continue;
            };
            let maximized = self.stack.is_maximized(id);
            let fullscreen = self.stack.is_fullscreen(id);
            managed.configure(rect, maximized, fullscreen, focused == Some(id));
            self.space.map_element(managed.window.clone(), (rect.x, rect.y), false);
        }

        for popup in &self.x11_popups {
            self.space.raise_element(popup, false);
        }
        self.sync_x11_stacking();
        self.sync_keyboard_focus();
        self.sync_taskbars();
        self.sync_title_bars();
        self.prefer_scales();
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
        self.update_hovered(location);
        if pointer.current_focus() != under.map(|(surface, _)| surface) {
            self.on_pointer_motion(location, InputTime::now());
        }
    }
}
