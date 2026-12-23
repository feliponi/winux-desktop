//! Who draws the title bar of a window: we do, unless the application prefers to.

use std::sync::Mutex;

use smithay::{
    desktop::Window,
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
            Mode as KdeMode, OrgKdeKwinServerDecoration,
        },
        wayland_server::{WEnum, protocol::wl_surface::WlSurface},
    },
    wayland::{
        compositor::with_states,
        shell::{
            kde::decoration::{KdeDecorationHandler, KdeDecorationState},
            xdg::{ToplevelSurface, decoration::XdgDecorationHandler},
        },
    },
};

use crate::{state::Winux, xwayland};

/// What an application asked for with the older protocol of KDE, which GTK uses.
#[derive(Default)]
struct OlderChoice(Mutex<Option<KdeMode>>);

fn older_choice(surface: &WlSurface) -> bool {
    with_states(surface, |states| {
        let choice = states.data_map.get::<OlderChoice>();
        choice.is_some_and(|choice| *choice.0.lock().unwrap() == Some(KdeMode::Server))
    })
}

/// Whether what a window shows now goes with a title bar of ours.
pub fn wants_title_bar(window: &Window) -> bool {
    if let Some(surface) = window.x11_surface() {
        return xwayland::wants_title_bar(surface);
    }
    let Some(toplevel) = window.toplevel() else { return false };
    let mode = toplevel.with_committed_state(|state| state.and_then(|state| state.decoration_mode));
    mode.map_or_else(|| older_choice(toplevel.wl_surface()), |mode| mode == Mode::ServerSide)
}

/// The same for the next state that the application will be told.
pub fn will_have_title_bar(toplevel: &ToplevelSurface) -> bool {
    let mode = toplevel.with_pending_state(|state| state.decoration_mode);
    mode.map_or_else(|| older_choice(toplevel.wl_surface()), |mode| mode == Mode::ServerSide)
}

impl XdgDecorationHandler for Winux {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        self.choose_decoration(&toplevel, Mode::ServerSide);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: Mode) {
        self.choose_decoration(&toplevel, mode);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.choose_decoration(&toplevel, Mode::ServerSide);
    }

    /// The commit that follows takes the title bar away.
    fn decoration_destroyed(&mut self, _: ToplevelSurface) {}
}

impl Winux {
    /// It takes effect when the application has drawn itself accordingly, see `window_committed`.
    fn choose_decoration(&mut self, toplevel: &ToplevelSurface, mode: Mode) {
        toplevel.with_pending_state(|state| state.decoration_mode = Some(mode));
        self.decoration_chosen(toplevel);
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    /// A window that will open maximized has to leave room for the title bar.
    fn decoration_chosen(&mut self, toplevel: &ToplevelSurface) {
        let screen = self.stack.active_screen();
        if let Some(unmapped) =
            self.unmapped.iter().find(|unmapped| unmapped.window.toplevel() == Some(toplevel))
        {
            unmapped.update_size(screen);
        }
    }

    fn choose_older(&mut self, surface: &WlSurface, mode: Option<KdeMode>) {
        with_states(surface, |states| {
            let choice = states.data_map.get_or_insert_threadsafe(OlderChoice::default);
            *choice.0.lock().unwrap() = mode;
        });
        // This protocol has no states to wait for.
        if let Some(id) = self.id_for_surface(surface) {
            self.update_title_bar(id);
        }
        let mut toplevels = self.xdg_shell_state.toplevel_surfaces().iter();
        if let Some(toplevel) = toplevels.find(|it| it.wl_surface() == surface).cloned() {
            self.decoration_chosen(&toplevel);
        }
    }
}

impl KdeDecorationHandler for Winux {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.kde_decoration_state
    }

    fn new_decoration(&mut self, surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        self.choose_older(surface, Some(KdeMode::Server));
        decoration.mode(KdeMode::Server);
    }

    fn request_mode(
        &mut self,
        surface: &WlSurface,
        decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<KdeMode>,
    ) {
        if let WEnum::Value(mode) = mode {
            self.choose_older(surface, Some(mode));
            decoration.mode(mode);
        }
    }

    fn release(&mut self, _: &OrgKdeKwinServerDecoration, surface: &WlSurface) {
        self.choose_older(surface, None);
    }
}
