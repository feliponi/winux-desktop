//! Surface commits and buffers.

use smithay::{
    backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state},
    desktop::PopupKind,
    reexports::wayland_server::{
        Client,
        protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface,
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::state::{ClientState, Winux};

impl CompositorHandler for Winux {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.window_for_surface(&root) {
                window.on_commit();
            }
        }
        self.commit_unmapped(surface);
        self.commit_popup(surface);
    }
}

impl Winux {
    /// Sends the first configure, then maps the window once it has something to show.
    fn commit_unmapped(&mut self, surface: &WlSurface) {
        let Some(index) = self.unmapped.iter().position(|window| {
            window.toplevel().is_some_and(|toplevel| toplevel.wl_surface() == surface)
        }) else {
            return;
        };
        let has_buffer =
            with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false);
        if has_buffer {
            let window = self.unmapped.remove(index);
            window.on_commit();
            self.map_window(window);
        } else if let Some(toplevel) = self.unmapped[index].toplevel()
            && !toplevel.is_initial_configure_sent()
        {
            toplevel.send_configure();
        }
    }

    fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
            && let Err(err) = popup.send_configure()
        {
            tracing::warn!(%err, "could not configure popup");
        }
    }
}

impl BufferHandler for Winux {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for Winux {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}
