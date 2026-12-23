//! Panels, menus and wallpapers: surfaces anchored to the screen instead of floating.

use smithay::{
    desktop::{
        LayerSurface, PopupKind, WindowSurfaceType, get_popup_toplevel_coords, layer_map_for_output,
    },
    output::Output,
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    utils::{Logical, Point},
    wayland::{
        compositor::with_states,
        shell::{
            wlr_layer::{
                ExclusiveZone, KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface,
                LayerSurfaceData, WlrLayerShellHandler, WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};

use crate::{handlers::compositor::has_buffer, screens::Display, state::Winux};

/// Marks a menu that has been on screen, so that it gets the keyboard only once.
struct Shown;

/// Whether a surface is a menu such as Start: in front, able to use the keyboard, and without space
/// reserved for it, unlike a panel. It gets the keyboard when it appears.
pub fn is_menu(layer: &LayerSurface) -> bool {
    let state = layer.cached_state();
    matches!(state.layer, Layer::Top | Layer::Overlay)
        && state.keyboard_interactivity == KeyboardInteractivity::OnDemand
        && !matches!(state.exclusive_zone, ExclusiveZone::Exclusive(_))
}

impl WlrLayerShellHandler for Winux {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = match output.as_ref().and_then(Output::from_resource) {
            // The screen went away while the request was on its way.
            Some(output) if self.displays.iter().all(|display| display.output != output) => {
                surface.send_close();
                return;
            }
            Some(output) => output,
            None => self.active_display().output.clone(),
        };
        let layer = LayerSurface::new(surface, namespace);
        if let Err(err) = layer_map_for_output(&output).map_layer(&layer) {
            tracing::warn!(%err, "could not add layer surface");
        }
        self.prefer_scales();
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for display in &self.displays {
            let mut map = layer_map_for_output(&display.output);
            let layer = map.layers().find(|layer| *layer.layer_surface() == surface).cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
            }
        }
        self.update_work_area();
        self.sync_layout();
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        self.unconstrain_layer_popup(&popup);
    }
}

impl Winux {
    /// Handles a commit if it was for a layer surface.
    pub fn commit_layer(&mut self, surface: &WlSurface) {
        let Some((layer, output)) = self.layer_for_surface(surface) else { return };
        // Arrange first: the configure has to contain the resulting size.
        layer_map_for_output(output).arrange();
        let configured = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .is_some_and(|data| data.lock().unwrap().initial_configure_sent)
        });
        if !configured {
            layer.layer_surface().send_configure();
        }
        if has_buffer(surface) && is_menu(&layer) {
            let first = with_states(surface, |states| {
                states.data_map.insert_if_missing_threadsafe(|| Shown)
            });
            if first {
                self.clicked_layer = Some(layer);
            }
        }
        self.update_work_area();
        self.sync_keyboard_focus();
    }

    /// The layers of a screen in front of and behind the windows, each from top to bottom. A
    /// fullscreen window covers normal panels.
    pub fn layers(&self, display: &Display) -> (&'static [Layer], &'static [Layer]) {
        const LAYERS: [Layer; 4] = [Layer::Overlay, Layer::Top, Layer::Bottom, Layer::Background];
        LAYERS.split_at(if self.stack.is_covered(display.id) { 1 } else { 2 })
    }

    /// Finds the surface at a position on the given layers, listed from top to bottom.
    pub fn layer_surface_under(
        &self,
        layers: &[Layer],
        pos: Point<f64, Logical>,
    ) -> Option<(LayerSurface, WlSurface, Point<f64, Logical>)> {
        let output = &self.display_at(pos).output;
        let screen = self.space.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        layers.iter().find_map(|&level| {
            map.layers_on(level).rev().find_map(|layer| {
                let origin = map.layer_geometry(layer)?.loc + screen;
                let (surface, offset) =
                    layer.surface_under(pos - origin.to_f64(), WindowSurfaceType::ALL)?;
                Some((layer.clone(), surface, (origin + offset).to_f64()))
            })
        })
    }

    /// The layer surface that should have the keyboard instead of a window, if any. One behind a
    /// fullscreen window cannot be seen, so it does not get it.
    pub fn keyboard_layer(&self) -> Option<LayerSurface> {
        let layers = |level| {
            let visible = move |display: &&Display| self.layers(display).0.contains(&level);
            self.displays.iter().filter(visible).flat_map(move |display| {
                let map = layer_map_for_output(&display.output);
                map.layers_on(level).rev().cloned().collect::<Vec<_>>()
            })
        };
        let exclusive = [Layer::Overlay, Layer::Top].into_iter().flat_map(layers).find(|layer| {
            layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
        });
        let clicked = self.clicked_layer.as_ref().filter(|clicked| {
            clicked.can_receive_keyboard_focus()
                && self.displays.iter().any(|display| {
                    layer_map_for_output(&display.output).layers().any(|layer| layer == *clicked)
                        && (clicked.layer() == Layer::Overlay || !self.stack.is_covered(display.id))
                })
        });
        exclusive.or(clicked.cloned())
    }

    /// Keeps a panel's popup inside its screen.
    pub fn unconstrain_layer_popup(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Some((layer, output)) = smithay::desktop::find_popup_root_surface(&kind)
            .ok()
            .and_then(|root| self.layer_for_surface(&root))
        else {
            return;
        };
        let origin = layer_map_for_output(output).layer_geometry(&layer);
        let (Some(origin), Some(mut target)) = (origin, self.space.output_geometry(output)) else {
            return;
        };
        // Positions of panels are relative to their screen.
        target.loc = Point::default() - (get_popup_toplevel_coords(&kind) + origin.loc);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}
