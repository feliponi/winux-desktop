//! The screens, side by side. What they are drawn on is up to the backend.

use std::{collections::HashMap, time::Duration};

use smithay::{
    backend::input::InputTime,
    desktop::{
        LayerSurface, PopupKind, Window, WindowSurfaceType, find_popup_root_surface,
        layer_map_for_output,
    },
    output::{Output, Scale},
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{backend::GlobalId, protocol::wl_surface::WlSurface},
    },
    utils::{Logical, Physical, Point, Rectangle, Size},
    wayland::{
        compositor::{SurfaceData, get_parent},
        fractional_scale::with_fractional_scale,
    },
};
use winux_wm::{Rect, Screen};

use crate::{backend::Backend, input::confine, state::Winux};

/// A client may still ask for a screen that has just gone.
const GLOBAL_LIFETIME: Duration = Duration::from_secs(10);

pub struct Display {
    /// Unique, also among screens that are gone.
    pub id: u32,
    pub output: Output,
    /// What the settings call it. Unlike the name of the output, it stays with the monitor.
    pub name: String,
    /// Something changed since the last frame.
    pub outdated: bool,
    default_scale: f64,
    global: GlobalId,
}

impl Display {
    pub fn scale(&self) -> f64 {
        self.output.current_scale().fractional_scale()
    }

    pub fn pixels(&self) -> Size<i32, Physical> {
        self.output.current_mode().map_or(Size::default(), |mode| mode.size)
    }
}

fn prefer_scale(states: &SurfaceData, scale: f64) {
    with_fractional_scale(states, |state| state.set_preferred_scale(scale));
}

/// A size or a place.
type Pair = (i32, i32);

/// Chooses places for screens of these sizes. Those without a wish, or with one that covers another screen,
/// go to the right of the others. The desktop begins at 0, 0.
fn places(screens: &[(Pair, Option<Pair>)]) -> Vec<Pair> {
    let mut chosen: HashMap<usize, Rect> = HashMap::new();
    for (index, &((w, h), wish)) in screens.iter().enumerate() {
        // Far away, coordinates would no longer fit the protocols.
        let wish = wish.filter(|(x, y)| x.abs() < 16_000 && y.abs() < 16_000);
        let Some((x, y)) = wish else { continue };
        let covers = |other: &Rect| {
            x < other.x + other.w && other.x < x + w && y < other.y + other.h && other.y < y + h
        };
        if !chosen.values().any(covers) {
            chosen.insert(index, Rect::new(x, y, w, h));
        }
    }
    let left = chosen.values().map(|it| it.x).min().unwrap_or(0);
    let top = chosen.values().map(|it| it.y).min().unwrap_or(0);
    let mut right = chosen.values().map(|it| it.x + it.w).max().unwrap_or(0);
    let mut result = Vec::new();
    for (index, &((w, _), _)) in screens.iter().enumerate() {
        result.push(match chosen.get(&index) {
            Some(rect) => (rect.x - left, rect.y - top),
            None => {
                right += w;
                (right - w - left, 0)
            }
        });
    }
    result
}

impl Winux {
    pub fn add_display(&mut self, name: String, output: Output, default_scale: f64) {
        let id = self.next_display_id;
        self.next_display_id += 1;
        let global = output.create_global::<Self>(&self.display_handle);
        self.displays.push(Display { id, output, name, outdated: true, default_scale, global });
    }

    pub fn remove_display(&mut self, Display { output, global, .. }: Display) {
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

    /// Gives the screens the scales and places of the settings. Call this after any of them changed.
    pub fn arrange_screens(&mut self) {
        let mut wishes = Vec::new();
        for Display { output, name, default_scale, .. } in &self.displays {
            let settings = self.screen_settings.get(name);
            let scale = settings
                .and_then(|it| it.scale)
                .filter(|scale| (0.5..=4.0).contains(scale))
                .unwrap_or(*default_scale);
            if output.current_scale().fractional_scale() != scale {
                output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
            }
            // Its size follows from the scale.
            self.space.map_output(output, (0, 0));
            let size = self.space.output_geometry(output).unwrap_or_default().size;
            wishes.push(((size.w, size.h), settings.and_then(|it| it.position)));
        }
        for (Display { output, name, .. }, place) in self.displays.iter().zip(places(&wishes)) {
            tracing::debug!("screen \"{name}\" at {},{}", place.0, place.1);
            output.change_current_state(None, None, None, Some(place.into()));
            self.space.map_output(output, place);
            layer_map_for_output(output).arrange();
        }
        self.update_work_area();
        self.prefer_scales();
        self.sync_title_bars();
        // Where the pointer was, there may be nothing any more.
        if matches!(self.backend, Backend::Hardware(_))
            && let Some(pointer) = self.seat.get_pointer()
            && !self.displays.is_empty()
        {
            let location = pointer.current_location();
            let screen = self.space.output_geometry(&self.display_at(location).output);
            let inside = confine(location, screen.unwrap_or_default());
            self.on_pointer_motion(inside, InputTime::now());
        }
        self.queue_redraw();
    }

    /// The screen that a window belongs to, or a menu of X11.
    pub fn output_of(&self, window: &Window) -> &Output {
        let id = self.windows.iter().find(|(_, managed)| managed.window == *window).map(|it| *it.0);
        let screen = id.and_then(|id| self.stack.screen_of(id)).map(|screen| screen.id);
        match self.displays.iter().find(|display| Some(display.id) == screen) {
            Some(display) => &display.output,
            None => {
                let location = self.space.element_location(window).unwrap_or_default();
                &self.display_at(location.to_f64()).output
            }
        }
    }

    /// Tells applications how large to draw, which depends on the screen that they are on.
    pub fn prefer_scales(&self) {
        for managed in self.windows.values() {
            let scale = self.output_of(&managed.window).current_scale().fractional_scale();
            managed.window.with_surfaces(|_, states| prefer_scale(states, scale));
        }
        for display in &self.displays {
            for layer in layer_map_for_output(&display.output).layers() {
                layer.with_surfaces(|_, states| prefer_scale(states, display.scale()));
            }
        }
    }

    /// The scale of the screen that a surface belongs to, as far as it is known.
    pub fn scale_for(&self, surface: &WlSurface) -> f64 {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let popup: Option<PopupKind> = self.popups.find_popup(&root);
        if let Some(parent) = popup.and_then(|popup| find_popup_root_surface(&popup).ok()) {
            root = parent;
        }
        let window = self.windows.values().find(|managed| {
            managed.window.toplevel().is_some_and(|toplevel| *toplevel.wl_surface() == root)
        });
        let output = match (window, self.layer_for_surface(&root)) {
            (Some(managed), _) => self.output_of(&managed.window),
            (None, Some((_, output))) => output,
            (None, None) => &self.active_display().output,
        };
        output.current_scale().fractional_scale()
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

#[cfg(test)]
mod tests {
    use super::places;

    #[test]
    fn screens_never_cover_each_other() {
        let (wide, small) = ((1920, 1080), (1280, 800));
        let cases = [
            // Without wishes, one after the other.
            (vec![(wide, None), (small, None)], vec![(0, 0), (1920, 0)]),
            // The other way round, with the third one behind them.
            (
                vec![(wide, Some((1920, 0))), (wide, Some((0, 0))), (small, None)],
                vec![(1920, 0), (0, 0), (3840, 0)],
            ),
            // Above and to the left: the desktop still begins at 0, 0.
            (vec![(wide, Some((0, 0))), (small, Some((-100, -800)))], vec![(100, 800), (0, 0)]),
            // One on top of the other.
            (vec![(wide, Some((0, 0))), (wide, Some((100, 0)))], vec![(0, 0), (1920, 0)]),
            // One monitor of two is gone.
            (vec![(wide, Some((1920, 0)))], vec![(0, 0)]),
            (vec![(wide, Some((i32::MAX, 0)))], vec![(0, 0)]),
        ];
        for (screens, expected) in cases {
            assert_eq!(places(&screens), expected, "{screens:?}");
        }
    }
}
