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
        // Often it is not known yet what the surface will be. `prefer_scales` corrects that.
        let scale = self.scale_for(&surface);
        tracing::debug!("preferred_scale={scale}");
        with_states(&surface, |states| {
            with_fractional_scale(states, |state| state.set_preferred_scale(scale));
        });
    }
}
