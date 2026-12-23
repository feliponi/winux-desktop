//! Scripted input for automated tests. Each line is `<milliseconds> <command> [arguments]`, timed
//! from the moment the first window appears.

use std::time::{Duration, Instant};

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
    desktop::{LayerSurface, PopupManager, layer_map_for_output},
    input::{keyboard::Keycode, pointer::AxisFrame},
    reexports::calloop::timer::{TimeoutAction, Timer},
};

use crate::{
    focus::KeyboardFocus,
    handlers::{compositor::has_buffer, layer_shell::is_menu},
    input::{BTN_LEFT, BTN_RIGHT},
    state::Winux,
};

pub struct Step {
    at: Duration,
    command: Command,
}

#[derive(Clone)]
enum Command {
    Move(f64, f64),
    Button(u32, ButtonState),
    /// Turns the wheel by some notches, downwards if positive.
    Scroll(i32),
    Key(Vec<Keycode>, KeyState),
    Tap(Vec<Keycode>),
    Run(String),
    State,
    Screenshot(String),
    /// Resizes the host window, as a user would by dragging its border.
    ResizeHost(u32, u32),
    /// Connects or disconnects screens.
    Outputs(usize),
    /// Switches to another host window.
    UnfocusHost,
}

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| parse_line(line).ok_or_else(|| format!("bad input script line: {line}")))
        .collect()
}

fn parse_line(line: &str) -> Option<Step> {
    let (at, rest) = line.trim().split_once(' ')?;
    let (name, argument) = rest.split_once(' ').unwrap_or((rest, ""));
    let button = || match argument {
        "left" => Some(BTN_LEFT),
        "right" => Some(BTN_RIGHT),
        _ => None,
    };
    let command = match name {
        "move" => {
            let (x, y) = argument.split_once(' ')?;
            Command::Move(x.parse().ok()?, y.parse().ok()?)
        }
        "press" => Command::Button(button()?, ButtonState::Pressed),
        "release" => Command::Button(button()?, ButtonState::Released),
        "scroll" => Command::Scroll(argument.parse().ok()?),
        "down" => Command::Key(keys(argument)?, KeyState::Pressed),
        "up" => Command::Key(keys(argument)?, KeyState::Released),
        "key" => Command::Tap(keys(argument)?),
        "run" => Command::Run(argument.into()),
        "state" => Command::State,
        "outputs" => Command::Outputs(argument.parse().ok()?),
        "unfocus-host" => Command::UnfocusHost,
        "resize-host" => {
            let (w, h) = argument.split_once(' ')?;
            Command::ResizeHost(w.parse().ok()?, h.parse().ok()?)
        }
        "screenshot" => Command::Screenshot(argument.into()),
        _ => return None,
    };
    Some(Step { at: Duration::from_millis(at.parse().ok()?), command })
}

/// Parses `alt+shift+m` into key codes: the values in linux/input-event-codes.h plus 8.
fn keys(names: &str) -> Option<Vec<Keycode>> {
    names
        .split('+')
        .map(|name| {
            let code = match name {
                "alt" => 56,
                "brightness-down" => 224,
                "mute" => 113,
                "volume-down" => 114,
                "volume-up" => 115,
                "microphone-mute" => 190,
                "brightness-up" => 225,
                "shift" => 42,
                "ctrl" => 29,
                "c" => 46,
                "v" => 47,
                "q" => 16,
                "e" => 18,
                "u" => 22,
                "j" => 36,
                "n" => 49,
                "m" => 50,
                "a" => 30,
                "l" => 38,
                "s" => 31,
                "f" => 33,
                "o" => 24,
                "t" => 20,
                "w" => 17,
                "r" => 19,
                "y" => 21,
                "i" => 23,
                "p" => 25,
                "d" => 32,
                "g" => 34,
                "h" => 35,
                "k" => 37,
                "z" => 44,
                "x" => 45,
                "b" => 48,
                "space" => 57,
                "esc" => 1,
                "enter" => 28,
                "up" => 103,
                "left" => 105,
                "right" => 106,
                "down" => 108,
                "f11" => 87,
                _ => return None,
            };
            Some(Keycode::new(code + 8))
        })
        .collect()
}

impl Winux {
    /// Schedules the script, if there is one that has not started.
    pub fn start_script(&mut self) {
        for Step { at, command } in self.script.take().unwrap_or_default() {
            let timer = Timer::from_duration(at);
            let result = self.loop_handle.insert_source(timer, move |_, _, state| {
                state.run_step(command.clone());
                TimeoutAction::Drop
            });
            if let Err(err) = result {
                tracing::error!(%err, "could not schedule input");
            }
        }
    }

    fn run_step(&mut self, command: Command) {
        let time = InputTime::now();
        match command {
            Command::Move(x, y) => self.on_pointer_motion((x, y).into(), time),
            Command::Scroll(notches) => {
                let Some(pointer) = self.seat.get_pointer() else { return };
                let frame = AxisFrame::new(time)
                    .source(AxisSource::Wheel)
                    .value(Axis::Vertical, f64::from(notches) * 15.0)
                    .v120(Axis::Vertical, notches * 120);
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            Command::Button(button, state) => {
                // Some menus open on the press, others on the release.
                if state == ButtonState::Pressed || self.input_at.is_some() {
                    self.input_at = Some(Instant::now());
                }
                self.on_button(button, state, time);
            }
            Command::Key(keys, state) => {
                keys.into_iter().for_each(|key| self.on_key(key, state, time));
            }
            Command::Tap(keys) => {
                self.input_at = Some(Instant::now());
                for &key in &keys {
                    self.on_key(key, KeyState::Pressed, time);
                }
                for &key in keys.iter().rev() {
                    self.on_key(key, KeyState::Released, time);
                }
            }
            Command::Run(command) => self.spawn(&command),
            Command::State => self.log_layout(),
            Command::Outputs(count) => self.set_screen_count(count),
            Command::UnfocusHost => self.host_focus_lost(),
            Command::ResizeHost(w, h) => {
                let size = smithay::reexports::winit::dpi::PhysicalSize::new(w, h);
                // Wayland applies the size at once and sends no event for it.
                if self.backend.window().request_surface_size(size.into()).is_some() {
                    self.arrange_screens();
                }
            }
            Command::Screenshot(path) => {
                if let Err(err) = self.screenshot(&path) {
                    tracing::error!(%err, "could not take screenshot");
                }
            }
        }
    }

    /// Logs the time from a click or key to the first frame that shows a menu.
    pub fn log_menu_latency(&mut self) {
        let is_menu_shown = |layer: &LayerSurface| {
            (is_menu(layer) && has_buffer(layer.wl_surface()))
                || PopupManager::popups_for_surface(layer.wl_surface())
                    .any(|(popup, _)| has_buffer(popup.wl_surface()))
        };
        let shown = self
            .displays
            .iter()
            .any(|display| layer_map_for_output(&display.output).layers().any(is_menu_shown));
        if shown
            && !self.menu_shown
            && let Some(input) = self.input_at.take()
        {
            tracing::info!("menu_ms={}", input.elapsed().as_millis());
        }
        self.menu_shown = shown;
    }

    /// Logs the visible windows from bottom to top.
    fn log_layout(&self) {
        let visible = self.stack.visible();
        let keyboard = self.seat.get_keyboard().and_then(|keyboard| keyboard.current_focus());
        if visible.is_empty() {
            tracing::info!("layout empty");
        }
        for id in visible {
            let (Some(managed), Some(rect)) = (self.windows.get(&id), self.stack.geometry(id))
            else {
                continue;
            };
            tracing::info!(
                "layout app_id={} x={} y={} w={} h={} maximized={} focused={} keyboard={} bar={}",
                managed.app_id,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                self.stack.is_maximized(id),
                self.stack.focused() == Some(id),
                keyboard.is_some() && keyboard == Some(KeyboardFocus::window(&managed.window)),
                self.stack.shows_title_bar(id),
            );
        }
    }
}
