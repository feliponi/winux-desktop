//! Lets a taskbar list and control windows, through `wlr-foreign-toplevel-management`. Smithay only
//! has the newer protocol that lists windows without controlling them.

use std::collections::HashMap;

use smithay::{
    input::Seat,
    reexports::{
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1},
            zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1},
        },
        wayland_server::{Client, DataInit, DisplayHandle, New, Resource, backend::ClientId},
    },
    wayland::{Dispatch2, GlobalDispatch2},
};
use winux_wm::WindowId;

use crate::state::Winux;

const VERSION: u32 = 3;

/// User data of the global and of the manager objects.
pub struct Manager;

/// What taskbars know about a window.
#[derive(Debug, Clone, PartialEq)]
struct Info {
    title: String,
    app_id: String,
    maximized: bool,
    minimized: bool,
    activated: bool,
    fullscreen: bool,
}

impl Info {
    fn states(&self, version: u32) -> Vec<u8> {
        [
            (self.maximized, handle::State::Maximized),
            (self.minimized, handle::State::Minimized),
            (self.activated, handle::State::Activated),
            // Older taskbars do not know this state.
            (self.fullscreen && version >= 2, handle::State::Fullscreen),
        ]
        .into_iter()
        .filter(|(set, _)| *set)
        .flat_map(|(_, state)| u32::from(state).to_ne_bytes())
        .collect()
    }

    /// Sends what differs from `old`, or everything.
    fn send(&self, handle: &ZwlrForeignToplevelHandleV1, old: Option<&Info>) {
        if old.is_none_or(|old| old.title != self.title) {
            handle.title(self.title.clone());
        }
        if old.is_none_or(|old| old.app_id != self.app_id) {
            handle.app_id(self.app_id.clone());
        }
        let states = self.states(handle.version());
        if old.is_none_or(|old| old.states(handle.version()) != states) {
            handle.state(states);
        }
        handle.done();
    }
}

struct Entry {
    info: Info,
    handles: Vec<ZwlrForeignToplevelHandleV1>,
}

#[derive(Default)]
pub struct TaskbarState {
    managers: Vec<ZwlrForeignToplevelManagerV1>,
    windows: HashMap<WindowId, Entry>,
}

impl TaskbarState {
    pub fn new(dh: &DisplayHandle) -> Self {
        dh.create_global::<Winux, ZwlrForeignToplevelManagerV1, _>(VERSION, Manager);
        Self::default()
    }
}

/// Announces a window to one taskbar.
fn announce(
    dh: &DisplayHandle,
    manager: &ZwlrForeignToplevelManagerV1,
    id: WindowId,
    entry: &mut Entry,
) {
    let Some(client) = manager.client() else { return };
    let Ok(handle) = client.create_resource::<_, _, Winux>(dh, manager.version(), id) else {
        return;
    };
    manager.toplevel(&handle);
    entry.info.send(&handle, None);
    entry.handles.push(handle);
}

impl Winux {
    /// Tells taskbars what changed since the last call.
    pub fn sync_taskbars(&mut self) {
        let focused = self.stack.focused();
        let dh = &self.display_handle;
        let TaskbarState { managers, windows } = &mut self.taskbars;
        windows.retain(|id, entry| {
            let open = self.windows.contains_key(id);
            if !open {
                entry.handles.iter().for_each(|handle| handle.closed());
            }
            open
        });
        for (&id, managed) in &self.windows {
            let info = Info {
                title: managed.title(),
                app_id: managed.app_id.clone(),
                maximized: self.stack.is_maximized(id),
                minimized: self.stack.is_minimized(id),
                activated: focused == Some(id),
                fullscreen: self.stack.is_fullscreen(id),
            };
            if let Some(entry) = windows.get_mut(&id) {
                if entry.info != info {
                    entry.handles.iter().for_each(|handle| info.send(handle, Some(&entry.info)));
                    entry.info = info;
                }
            } else {
                let mut entry = Entry { info, handles: Vec::new() };
                managers.iter().for_each(|manager| announce(dh, manager, id, &mut entry));
                windows.insert(id, entry);
            }
        }
    }

    /// Brings a window to the front because the user asked for it.
    pub fn activate_window(&mut self, id: WindowId) {
        self.clicked_layer = None;
        self.stack.focus(id);
        self.sync_layout();
    }
}

impl GlobalDispatch2<ZwlrForeignToplevelManagerV1, Winux> for Manager {
    fn bind(
        &self,
        state: &mut Winux,
        dh: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrForeignToplevelManagerV1>,
        data_init: &mut DataInit<'_, Winux>,
    ) {
        let manager = data_init.init(resource, Manager);
        // In order of creation, so that a restarted taskbar shows windows in the same order.
        let mut windows: Vec<_> = state.taskbars.windows.iter_mut().collect();
        windows.sort_by_key(|(id, _)| id.0);
        for (&id, entry) in windows {
            announce(dh, &manager, id, entry);
        }
        state.taskbars.managers.push(manager);
    }
}

impl Dispatch2<ZwlrForeignToplevelManagerV1, Winux> for Manager {
    fn request(
        &self,
        state: &mut Winux,
        _: &Client,
        manager: &ZwlrForeignToplevelManagerV1,
        request: manager::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Winux>,
    ) {
        if let manager::Request::Stop = request {
            state.taskbars.managers.retain(|other| other != manager);
            manager.finished();
        }
    }

    fn destroyed(&self, state: &mut Winux, _: ClientId, manager: &ZwlrForeignToplevelManagerV1) {
        state.taskbars.managers.retain(|other| other != manager);
    }
}

impl Dispatch2<ZwlrForeignToplevelHandleV1, Winux> for WindowId {
    fn request(
        &self,
        state: &mut Winux,
        _: &Client,
        _: &ZwlrForeignToplevelHandleV1,
        request: handle::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Winux>,
    ) {
        use handle::Request;
        let id = *self;
        let Some(managed) = state.windows.get(&id) else { return };
        match request {
            Request::Activate { seat } if Seat::<Winux>::from_resource(&seat).is_some() => {
                state.activate_window(id);
            }
            Request::UnsetMinimized if state.stack.is_minimized(id) => state.activate_window(id),
            Request::SetMinimized => {
                state.stack.minimize(id);
                state.sync_layout();
            }
            Request::SetMaximized if !state.stack.is_maximized(id) => state.toggle_maximize(id),
            Request::UnsetMaximized if state.stack.is_maximized(id) => state.toggle_maximize(id),
            Request::SetFullscreen { .. } => state.set_fullscreen(id, true),
            Request::UnsetFullscreen => state.set_fullscreen(id, false),
            Request::Close => managed.close(),
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Winux, _: ClientId, handle: &ZwlrForeignToplevelHandleV1) {
        if let Some(entry) = state.taskbars.windows.get_mut(self) {
            entry.handles.retain(|other| other != handle);
        }
    }
}
