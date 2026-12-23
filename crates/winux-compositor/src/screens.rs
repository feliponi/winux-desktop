//! The screens. Nested, they are parts of one host window, side by side.

use std::time::Duration;

use smithay::{
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{backend::GlobalId, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};
use winux_wm::{Rect, Screen};

use crate::state::Winux;

/// A client may still ask for a screen that has just gone.
const GLOBAL_LIFETIME: Duration = Duration::from_secs(10);

pub struct Display {
    /// Unique, also among screens that are gone.
    pub id: u32,
    pub output: Output,
    global: GlobalId,
}

impl Winux {
    /// Adds or removes screens at the right, sharing the host window among them.
    pub fn set_screen_count(&mut self, count: usize) {
        while self.displays.len() > count.max(1) {
            if let Some(display) = self.displays.pop() {
                self.remove_display(display);
            }
        }
        while self.displays.len() < count {
            self.add_display();
        }
        self.arrange_screens();
    }

    fn add_display(&mut self) {
        let id = self.next_display_id;
        self.next_display_id += 1;
        let output = Output::new(
            format!("winux-{}", id + 1),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Winux".into(),
                model: "Nested".into(),
                serial_number: "Unknown".into(),
            },
        );
        output.change_current_state(
            None,
            Some(Transform::Flipped180),
            Some(Scale::Fractional(self.scale)),
            None,
        );
        let global = output.create_global::<Self>(&self.display_handle);
        self.displays.push(Display { id, output, global });
    }

    fn remove_display(&mut self, Display { output, global, .. }: Display) {
        self.dismiss_menu();
        let mut map = layer_map_for_output(&output);
        for layer in map.layers().cloned().collect::<Vec<_>>() {
            layer.layer_surface().send_close();
            map.unmap_layer(&layer);
        }
        drop(map);
        self.space.unmap_output(&output);
        self.display_handle.disable_global::<Self>(global.clone());
        let timer = Timer::from_duration(GLOBAL_LIFETIME);
        let result = self.loop_handle.insert_source(timer, move |_, _, state| {
            state.display_handle.remove_global::<Self>(global.clone());
            TimeoutAction::Drop
        });
        if let Err(err) = result {
            tracing::warn!(%err, "could not schedule the end of a screen");
        }
    }

    /// Gives every screen its part of the host window.
    pub fn arrange_screens(&mut self) {
        let size = self.backend.window_size();
        let count = self.displays.len() as i32;
        let mut x = 0;
        for (index, Display { output, .. }) in (0..).zip(&self.displays) {
            // The last one gets what the division leaves over.
            let (start, end) = (size.w * index / count, size.w * (index + 1) / count);
            let part: Size<i32, Physical> = (end - start, size.h).into();
            let mode = Mode { size: part, refresh: 60_000 };
            for old in output.modes().into_iter().filter(|old| *old != mode) {
                output.delete_mode(old);
            }
            output.change_current_state(Some(mode), None, None, Some((x, 0).into()));
            output.set_preferred(mode);
            self.space.map_output(output, (x, 0));
            x += self.space.output_geometry(output).map_or(0, |geometry| geometry.size.w);
            layer_map_for_output(output).arrange();
        }
        self.damage_tracker = Self::new_damage_tracker(size, self.scale);
        self.update_work_area();
        self.queue_redraw();
    }

    /// All screens together.
    pub fn desktop_geometry(&self) -> Rectangle<i32, Logical> {
        let screens = self.displays.iter().filter_map(|it| self.space.output_geometry(&it.output));
        screens.reduce(Rectangle::merge).unwrap_or_default()
    }

    /// Recomputes the space that panels leave to windows.
    pub fn update_work_area(&mut self) {
        let screens: Vec<Screen> = self
            .displays
            .iter()
            .map(|Display { id, output, .. }| {
                let full = self.space.output_geometry(output).unwrap_or_default();
                let mut area = layer_map_for_output(output).non_exclusive_zone();
                area.loc += full.loc;
                let rect = |area: Rectangle<i32, Logical>| {
                    Rect::new(area.loc.x, area.loc.y, area.size.w, area.size.h)
                };
                Screen { id: *id, full: rect(full), work_area: rect(area) }
            })
            .collect();
        if screens == self.stack.screens() {
            return;
        }
        for Screen { work_area: area, .. } in
            screens.iter().filter(|screen| !self.stack.screens().contains(screen))
        {
            tracing::info!("work_area={},{},{},{}", area.x, area.y, area.w, area.h);
        }
        self.stack.set_screens(screens);
        self.sync_layout();
    }

    /// The screen at a position, or the nearest one.
    pub fn display_at(&self, point: Point<f64, Logical>) -> &Display {
        let point = point.to_i32_floor();
        let id = self.stack.screen_at((point.x, point.y)).id;
        self.displays.iter().find(|display| display.id == id).unwrap_or(&self.displays[0])
    }

    /// The screen where new things should appear.
    pub fn active_display(&self) -> &Display {
        let id = self.stack.active_screen().id;
        self.displays.iter().find(|display| display.id == id).unwrap_or(&self.displays[0])
    }

    /// Finds a panel or menu, and its screen.
    pub fn layer_for_surface(&self, surface: &WlSurface) -> Option<(LayerSurface, &Output)> {
        self.displays.iter().find_map(|Display { output, .. }| {
            let map = layer_map_for_output(output);
            let layer = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)?;
            Some((layer.clone(), output))
        })
    }
}
