//! Translates host input events into Wayland input, shortcuts and window drags.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        InputTime, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
        PointerMotionEvent,
    },
    desktop::PopupUngrabStrategy,
    input::{
        keyboard::{FilterResult, Keycode, Keysym},
        pointer::{AxisFrame, ButtonEvent, GrabStartData, MotionEvent},
    },
    reexports::wayland_server::Resource,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::seat::WaylandFocus,
};
use winux_wm::{Edges, WindowId};

use crate::{
    backend::Backend,
    keybindings::{Action, Mods, action_for, console_action, switcher_action},
    state::Winux,
};

// Button codes from linux/input-event-codes.h.
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;

/// Keeps the pointer on a screen. At the edges it stays on the last row of pixels, so that it still reaches what is
/// there.
pub fn confine(point: Point<f64, Logical>, screen: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    let within = |value: f64, start: i32, length: i32| {
        let start = f64::from(start);
        value.clamp(start, start + f64::from(length.max(1)) - 0.01)
    };
    let x = within(point.x, screen.loc.x, screen.size.w);
    (x, within(point.y, screen.loc.y, screen.size.h)).into()
}

impl Winux {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        #[cfg(feature = "test-input")]
        if self.scripted && matches!(self.backend, Backend::Window(_)) {
            return;
        }
        match event {
            InputEvent::Keyboard { event, .. } => {
                self.on_key(event.key_code(), event.state(), event.time());
            }
            InputEvent::PointerMotion { event, .. } => {
                let Some(pointer) = self.seat.get_pointer() else { return };
                let location = pointer.current_location() + event.delta();
                let screen = self.space.output_geometry(&self.display_at(location).output);
                let location = confine(location, screen.unwrap_or_default());
                self.on_pointer_motion(location, event.time());
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let size = self.picture_size();
                let place = event.position_transformed((size.w, size.h).into());
                let pos = self.shown_at((place.x, place.y).into());
                self.on_pointer_motion(pos, event.time());
            }
            InputEvent::PointerButton { event, .. } => {
                self.on_button(event.button_code(), event.state(), event.time());
            }
            InputEvent::PointerAxis { event, .. } => {
                let source = event.source();

                let horizontal_amount = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.
                });
                let vertical_amount = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.
                });
                let horizontal_amount_discrete = event.amount_v120(Axis::Horizontal);
                let vertical_amount_discrete = event.amount_v120(Axis::Vertical);

                let mut frame = AxisFrame::new(event.time()).source(source);
                if horizontal_amount != 0.0 {
                    frame = frame.value(Axis::Horizontal, horizontal_amount);
                    if let Some(discrete) = horizontal_amount_discrete {
                        frame = frame.v120(Axis::Horizontal, discrete as i32);
                    }
                }
                if vertical_amount != 0.0 {
                    frame = frame.value(Axis::Vertical, vertical_amount);
                    if let Some(discrete) = vertical_amount_discrete {
                        frame = frame.v120(Axis::Vertical, discrete as i32);
                    }
                }

                if source == AxisSource::Finger {
                    if event.amount(Axis::Horizontal) == Some(0.0) {
                        frame = frame.stop(Axis::Horizontal);
                    }
                    if event.amount(Axis::Vertical) == Some(0.0) {
                        frame = frame.stop(Axis::Vertical);
                    }
                }

                let Some(pointer) = self.seat.get_pointer() else { return };
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }

    pub fn on_key(&mut self, keycode: Keycode, state: KeyState, time: InputTime) {
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let serial = SERIAL_COUNTER.next_serial();
        let action = keyboard.input(self, keycode, state, serial, time, |data, modifiers, key| {
            if state == KeyState::Released {
                let before = data.suppressed_keys.len();
                data.suppressed_keys.retain(|&suppressed| suppressed != keycode);
                return if data.suppressed_keys.len() < before {
                    FilterResult::Intercept(None)
                } else {
                    FilterResult::Forward
                };
            }
            let symbol = key.raw_latin_sym_or_raw_current_sym().unwrap_or(Keysym::NoSymbol);
            let mods = Mods::from(modifiers);
            let console = matches!(data.backend, Backend::Hardware(_))
                .then(|| console_action(key.modified_sym()))
                .flatten();
            let action = match data.switcher {
                _ if console.is_some() => console,
                Some(_) => switcher_action(mods, symbol),
                None if symbol == Keysym::Escape && data.panel_menu_open() => {
                    Some(Action::CloseMenu)
                }
                None => action_for(mods, symbol),
            };
            match action {
                Some(action) => {
                    data.suppressed_keys.push(keycode);
                    FilterResult::Intercept(Some(action))
                }
                None => FilterResult::Forward,
            }
        });
        if let Some(Some(action)) = action {
            self.perform(action);
        }
        if self.switcher.is_some() && !keyboard.modifier_state().alt {
            self.finish_switch();
        }
    }

    fn perform(&mut self, action: Action) {
        // A menu would keep the keyboard, whatever the action does. `switch` sees to it itself.
        if !matches!(
            action,
            Action::Nothing
                | Action::Console(_)
                | Action::Quit
                | Action::Switch { .. }
                | Action::CancelSwitch
                | Action::Brightness { .. }
                | Action::Volume { .. }
                | Action::Mute { .. }
        ) {
            self.dismiss_menu();
        }
        let focused = self.stack.focused();
        match action {
            Action::Quit => {
                tracing::info!("quit requested");
                self.loop_signal.stop();
            }
            Action::Console(number) => {
                if let Backend::Hardware(hardware) = &mut self.backend {
                    hardware.switch_console(number);
                }
            }
            Action::Close => {
                if let Some(id) = focused {
                    self.windows[&id].close();
                }
            }
            Action::ToggleMaximize => {
                if let Some(id) = focused {
                    self.toggle_maximize(id);
                }
            }
            Action::Minimize => {
                if let Some(id) = focused {
                    self.stack.minimize(id);
                }
            }
            Action::ToggleStart => {
                let output = self.active_display().output.name();
                self.tell_interface(&winux_ipc::Event::ToggleStart { output });
            }
            Action::ToggleQuickSettings => {
                let output = self.active_display().output.name();
                self.tell_interface(&winux_ipc::Event::ToggleQuickSettings { output });
            }
            Action::Brightness { up } => {
                self.tell_interface(&winux_ipc::Event::Brightness { up });
            }
            Action::Volume { up } => self.tell_interface(&winux_ipc::Event::Volume { up }),
            Action::Mute { microphone } => {
                self.tell_interface(&winux_ipc::Event::Mute { microphone });
            }
            Action::Switch { back } => self.switch(back),
            Action::CancelSwitch => self.cancel_switch(),
            Action::Nothing | Action::CloseMenu => {}
            Action::Unminimize => {
                self.clicked_layer = None;
                self.stack.unminimize_last();
            }
            Action::FocusNext => {
                self.clicked_layer = None;
                self.stack.focus_next();
            }
        }
        self.sync_layout();
    }

    pub fn on_pointer_motion(&mut self, location: Point<f64, Logical>, time: InputTime) {
        let Some(pointer) = self.seat.get_pointer() else { return };
        self.stack.set_active_screen(self.display_at(location).id);
        let under = self.surface_under(location);
        self.update_hovered(location);
        if self.cursor_picture().is_some() || matches!(self.backend, Backend::Hardware(_)) {
            self.queue_redraw();
        }
        let serial = SERIAL_COUNTER.next_serial();
        pointer.motion(self, under, &MotionEvent { location, serial, time });
        pointer.frame(self);
    }

    pub fn on_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        let (Some(pointer), Some(keyboard)) = (self.seat.get_pointer(), self.seat.get_keyboard())
        else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let location = pointer.current_location();

        if state == ButtonState::Pressed {
            self.dismiss_menu_at(location);
        }
        if state == ButtonState::Pressed
            && !pointer.is_grabbed()
            && let Some(id) = self.focus_at(location)
        {
            let modifiers = keyboard.modifier_state();
            if modifiers.alt && !modifiers.ctrl && !modifiers.shift && !modifiers.logo {
                let start = GrabStartData { focus: None, button, location };
                match button {
                    BTN_LEFT => self.start_move(id, start, serial),
                    BTN_RIGHT => {
                        let edges = self.nearest_corner(id, location);
                        self.start_resize(id, edges, start, serial);
                    }
                    _ => {}
                }
            } else if button == BTN_LEFT
                && let Some((id, part)) = self.part_under(location)
            {
                self.frame_pressed(id, part, location);
            }
        }
        pointer.button(self, &ButtonEvent { button, state, serial, time });
        pointer.frame(self);
        if button == BTN_LEFT && state == ButtonState::Released {
            self.frame_released();
        }
    }

    /// Closes the open menu if the position belongs to another application. The press then goes on to
    /// whatever is there.
    fn dismiss_menu_at(&mut self, location: Point<f64, Logical>) {
        let Some(menu) = &mut self.menu else { return };
        let owner = menu.grab.current_grab().and_then(|focus| focus.wl_surface()?.client());
        let clicked = self.surface_under(location).and_then(|(surface, _)| surface.client());
        if clicked.is_none() || clicked != owner {
            self.dismiss_menu();
        }
    }

    /// Whether the open menu belongs to a panel such as the taskbar. The panel does not get keys for
    /// it; the menus of applications do.
    fn panel_menu_open(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| self.layer_for_surface(&menu.root).is_some())
    }

    pub fn dismiss_menu(&mut self) {
        if let Some(menu) = &mut self.menu {
            let _ = menu.grab.ungrab(PopupUngrabStrategy::All);
            self.menu_closed();
        }
    }

    /// Gives the keyboard to the panel or window at a position, and returns the window.
    fn focus_at(&mut self, location: Point<f64, Logical>) -> Option<WindowId> {
        let (front, _) = self.layers(self.display_at(location));
        if let Some((layer, ..)) = self.layer_surface_under(front, location) {
            if layer.can_receive_keyboard_focus() {
                self.clicked_layer = Some(layer);
                self.sync_layout();
            }
            return None;
        }
        let Some(id) = self.window_under(location) else {
            // The empty desktop: a menu that was open loses the keyboard.
            if self.clicked_layer.take().is_some() {
                self.sync_layout();
            }
            return None;
        };
        self.activate_window(id);
        Some(id)
    }

    fn nearest_corner(&self, id: WindowId, location: Point<f64, Logical>) -> Edges {
        let Some(rect) = self.stack.geometry(id) else { return Edges::default() };
        let left = location.x < f64::from(rect.x) + f64::from(rect.w) / 2.0;
        let top = location.y < f64::from(rect.y) + f64::from(rect.h) / 2.0;
        Edges { left, right: !left, top, bottom: !top }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_stays_on_the_screen() {
        let screen = Rectangle::new((1280, 0).into(), (1920, 1080).into());
        for (from, to) in [
            ((1500.5, 20.0), (1500.5, 20.0)),
            ((-5.0, -5.0), (1280.0, 0.0)),
            ((9000.0, 9000.0), (3199.99, 1079.99)),
        ] {
            assert_eq!(confine(from.into(), screen), to.into());
        }
    }
}
