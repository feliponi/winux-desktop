//! The quick settings: switches and levels in one panel above the taskbar.

use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, column, container, image, row, slider, space, text},
    window::Id,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_system::{
    bluetooth,
    network::{self, Link},
    sound::{self, Kind},
};

use winux_ui::style;

use crate::{
    app::{Bar, Message, Shell},
    icons, notifications,
};

const WIDTH: f32 = 340.0;
const MARGIN: f32 = 12.0;
/// How far the panel reaches into the screen from the right.
pub const REACH: f32 = WIDTH + MARGIN;
const PADDING: f32 = 14.0;
const TILE: f32 = 56.0;
const LEVEL: f32 = 44.0;
const GAP: f32 = 8.0;
/// The line with the button for the settings.
const FOOT: f32 = 36.0;

/// The panel while it is open.
pub struct QuickMenu {
    pub id: Id,
    pub bar: Id,
}

/// The symbols that belong to no other part.
pub struct Symbols {
    pub panel: image::Handle,
    gear: image::Handle,
    sun: image::Handle,
    moon: image::Handle,
    more: image::Handle,
}

impl Symbols {
    pub fn new() -> Self {
        let draw = |svg| icons::symbol(svg).expect("the built-in symbol is valid");
        Self {
            panel: draw(PANEL),
            gear: draw(icons::GEAR),
            sun: draw(SUN),
            moon: draw(MOON),
            more: draw(MORE),
        }
    }
}

/// Something to turn on and off.
struct Tile<'a> {
    symbol: image::Handle,
    name: &'a str,
    state: String,
    on: bool,
    press: Message,
    /// Opens the details.
    more: Option<Message>,
}

impl Shell {
    /// Whether there is anything to put in the panel.
    pub fn has_quick(&self) -> bool {
        let wifi = self.network.as_ref().is_some_and(|view| view.network.wifi.is_some());
        let sound = self.sound.as_ref().is_some_and(|view| {
            [Kind::Output, Kind::Input].iter().any(|&kind| view.sound.chosen(kind).is_some())
        });
        wifi || sound || self.bluetooth.is_some() || self.brightness.is_some()
    }

    fn tiles(&self, bar: Id) -> Vec<Tile<'_>> {
        let mut tiles = Vec::new();
        if let Some(view) = &self.network
            && let Some(wifi) = &view.network.wifi
        {
            let state = match view.network.current() {
                _ if !wifi.enabled => "Off",
                Some(network) if network.link == Link::Connecting => "Connecting...",
                Some(network) => &network.name,
                None => "Not connected",
            };
            tiles.push(Tile {
                symbol: view.wifi_symbol().clone(),
                name: "Wi-Fi",
                state: state.into(),
                on: wifi.enabled,
                press: Message::Network(network::Request::Enable(!wifi.enabled)),
                more: Some(Message::NetworkMenu(bar)),
            });
        }
        if let Some(view) = &self.bluetooth {
            let enabled = view.bluetooth.enabled;
            let devices = &view.bluetooth.devices;
            let mut connected = devices.iter().filter(|device| device.link == Link::Connected);
            let state = match (connected.next(), connected.count()) {
                _ if !enabled => "Off".into(),
                (None, _) => "On".into(),
                (Some(device), 0) => device.name.clone(),
                (Some(_), more) => format!("{} devices", more + 1),
            };
            tiles.push(Tile {
                symbol: view.symbol().clone(),
                name: "Bluetooth",
                state,
                on: enabled,
                press: Message::Bluetooth(bluetooth::Request::Enable(!enabled)),
                more: Some(Message::BluetoothMenu(bar)),
            });
        }
        if let Some(view) = &self.sound
            && let Some(device) = view.sound.chosen(Kind::Input)
        {
            tiles.push(Tile {
                symbol: view.symbol(Kind::Input, device),
                name: "Microphone",
                state: if device.muted { "Muted" } else { "On" }.into(),
                on: !device.muted,
                press: Message::Sound(sound::Request::ToggleMute(Kind::Input)),
                more: Some(Message::SoundMenu(bar)),
            });
        }
        // Always the last, so that it does not move the others.
        let quiet = self.notifications.quiet;
        tiles.push(Tile {
            symbol: self.symbols.moon.clone(),
            name: "Do not disturb",
            state: if quiet { "On" } else { "Off" }.into(),
            on: quiet,
            press: Message::Notification(notifications::Action::Quiet(!quiet)),
            more: None,
        });
        tiles
    }

    fn levels(&self) -> Vec<Element<'_, Message>> {
        let sound = self.sound.as_ref().and_then(|view| view.view_level(Kind::Output));
        let sound = sound.map(|level| level.map(Message::Sound));
        let brightness = self.brightness.map(|percent| {
            let symbol = image(self.symbols.sun.clone()).width(22).height(22);
            // At zero many screens turn off.
            let level = slider(1..=100, percent, Message::Brightness).style(style::level);
            row![container(symbol).center(36), level, text(percent.to_string()).size(13).width(28)]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        });
        sound.into_iter().chain(brightness).collect()
    }

    pub fn quick_height(&self) -> f32 {
        // The same on every screen.
        let tiles = self.bars.first().map_or(0, |bar| self.tiles(bar.id).len());
        let rows = tiles.div_ceil(2) as f32;
        2.0 * PADDING + rows * (TILE + GAP) + self.levels().len() as f32 * LEVEL + FOOT
    }

    pub fn quick_settings(&self, bar: &Bar) -> NewLayerShellSettings {
        let height = self.quick_height();
        NewLayerShellSettings {
            size: LayerSize::px(WIDTH as u32, height as u32),
            layer: Layer::Overlay,
            anchor: Anchor::Bottom | Anchor::Right,
            exclusive_zone: Some(0),
            margin: Some((0, MARGIN as i32, MARGIN as i32, 0)),
            // For Escape. It closes when it loses the keyboard.
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::GlobalName(bar.screen),
            events_transparent: false,
            namespace: Some("winux-quick-settings".into()),
            blur_option: Default::default(),
        }
    }

    pub fn view_quick(&self, menu: &QuickMenu) -> Element<'_, Message> {
        let mut rows = column![].spacing(GAP);
        let mut tiles = self.tiles(menu.bar).into_iter().map(|tile| self.view_tile(tile));
        while let Some(first) = tiles.next() {
            let second = tiles.next().unwrap_or_else(|| space().width(Length::Fill).into());
            rows = rows.push(row![first, second].spacing(GAP));
        }
        let levels = self.levels().into_iter().map(|level| container(level).center_y(LEVEL).into());
        let gear = self.app(icons::SETTINGS).map(|app| {
            let gear = image(self.symbols.gear.clone()).width(18).height(18);
            button(container(gear).center(Length::Fill))
                .padding(0)
                .width(36)
                .height(32)
                .style(style::flat(false))
                .on_press(Message::Launch(app.id.clone()))
        });
        let foot = container(row![].push(gear)).align_right(Length::Fill).align_bottom(FOOT);
        container(column![rows, column![column(levels), foot]].spacing(GAP))
            .padding(PADDING)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn view_tile<'a>(&self, tile: Tile<'a>) -> Element<'a, Message> {
        let line = |label| text(label).wrapping(text::Wrapping::None);
        let words = column![line(tile.name.to_string()).size(13), line(tile.state).size(11)];
        let face = row![
            image(tile.symbol).width(22).height(22),
            container(words).width(Length::Fill).clip(true)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let switch = button(container(face).center_y(Length::Fill))
            .padding(Padding::ZERO.left(10.0))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::bare)
            .on_press(tile.press);
        let more = tile.more.map(|message| {
            let symbol = image(self.symbols.more.clone()).width(14).height(14);
            button(container(symbol).center(Length::Fill))
                .padding(0)
                .width(28)
                .height(Length::Fill)
                .style(style::bare)
                .on_press(message)
        });
        container(row![switch].push(more))
            .style(style::tile(tile.on))
            .width(Length::Fill)
            .height(TILE)
            .into()
    }
}

const PANEL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M8 20 H34 M50 20 H56 M8 44 H14 M30 44 H56" stroke="#1b1b1b" stroke-width="4" stroke-linecap="round"/>
<circle cx="42" cy="20" r="7" fill="none" stroke="#1b1b1b" stroke-width="4"/>
<circle cx="22" cy="44" r="7" fill="none" stroke="#1b1b1b" stroke-width="4"/></svg>"##;
const SUN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<circle cx="32" cy="32" r="11" fill="none" stroke="#1b1b1b" stroke-width="4"/>
<path d="M32 6 V12 M32 52 V58 M6 32 H12 M52 32 H58 M14 14 L18 18 M46 46 L50 50 M14 50 L18 46 M46 18 L50 14" stroke="#1b1b1b" stroke-width="4" stroke-linecap="round"/></svg>"##;
const MOON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M26 10 A23 23 0 1 0 54 38 A19 19 0 0 1 26 10 Z" fill="none" stroke="#1b1b1b" stroke-width="4" stroke-linejoin="round"/></svg>"##;
const MORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M22 10 L44 32 L22 54" fill="none" stroke="#1b1b1b" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

#[cfg(test)]
mod tests {
    #[test]
    fn the_symbols_can_be_drawn() {
        super::Symbols::new();
    }
}
