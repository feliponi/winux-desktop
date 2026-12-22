//! Fractional scaling.

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::{
        compositor::with_states,
        fractional_scale::{FractionalScaleHandler, with_fractional_scale},
    },
};

use crate::state::Winux;

impl FractionalScaleHandler for Winux {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self.output.current_scale().fractional_scale();
        tracing::debug!("preferred_scale={scale}");
        with_states(&surface, |states| {
            with_fractional_scale(states, |state| state.set_preferred_scale(scale));
        });
    }
}
