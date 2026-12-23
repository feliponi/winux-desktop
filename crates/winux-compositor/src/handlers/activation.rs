//! Lets an application come to the front, but only as a result of user input.

use std::time::Duration;

use smithay::{
    input::Seat,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::xdg_activation::{
        XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
    },
};

use crate::state::Winux;

/// A slow application may need this long between being started and showing itself.
const TOKEN_LIFETIME: Duration = Duration::from_secs(30);

impl XdgActivationHandler for Winux {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.activation_state
    }

    /// Accepts a token if its input event is not older than the current keyboard focus. An
    /// application that lost the focus since then cannot take it back.
    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        self.activation_state.retain_tokens(|_, data| data.timestamp.elapsed() < TOKEN_LIFETIME);
        let Some((serial, seat)) = data.serial else { return false };
        Seat::<Self>::from_resource(&seat)
            .and_then(|seat| seat.get_keyboard())
            .and_then(|keyboard| keyboard.last_enter())
            .is_some_and(|enter| serial.is_no_older_than(&enter))
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.activation_state.remove_token(&token);
        if data.timestamp.elapsed() < TOKEN_LIFETIME
            && let Some(id) = self.id_for_surface(&surface)
        {
            self.activate_window(id);
        }
    }
}
