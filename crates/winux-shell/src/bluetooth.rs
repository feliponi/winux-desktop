//! The Bluetooth symbol in the taskbar and the menu with the paired devices.

use iced::{
    Element, Length, Padding,
    widget::{button, column, container, image, scrollable, text},
    window::Id,
};
use winux_system::{
    bluetooth::{Bluetooth, Device, Request},
    network::Link,
};

use winux_ui::{CROSS, hint, style, switch};

use crate::{app::Message, icons, status};

const PADDING: f32 = 10.0;
const TITLE: f32 = 40.0;
const ROW: f32 = 46.0;
/// More devices than this have to be scrolled.
const ROWS: usize = 8;

/// The devices and how they are drawn.
pub struct BluetoothView {
    pub bluetooth: Bluetooth,
    on: image::Handle,
    off: image::Handle,
    connected: image::Handle,
}

impl BluetoothView {
    pub fn new(bluetooth: Bluetooth) -> Self {
        let draw = |color, more| {
            icons::symbol(&symbol(color, more)).expect("the built-in symbol is valid")
        };
        Self {
            bluetooth,
            on: draw("#1b1b1b", ""),
            off: draw("#b4bac4", CROSS),
            connected: draw("#1b1b1b", DOTS),
        }
    }

    pub fn symbol(&self) -> &image::Handle {
        let in_use = self.bluetooth.devices.iter().any(|device| device.link == Link::Connected);
        match (self.bluetooth.enabled, in_use) {
            (false, _) => &self.off,
            (true, false) => &self.on,
            (true, true) => &self.connected,
        }
    }

    pub fn view(&self, bar: Id, open: bool) -> Element<'_, Message> {
        status::button(self.symbol(), open).on_press(Message::BluetoothMenu(bar)).into()
    }

    pub fn menu_height(&self) -> f32 {
        let rows = self.bluetooth.devices.len().clamp(1, ROWS);
        TITLE + rows as f32 * ROW + 2.0 * PADDING
    }

    pub fn view_menu(&self) -> Element<'_, Message> {
        let title = switch("Bluetooth", self.bluetooth.enabled, |enabled| {
            Message::Bluetooth(Request::Enable(enabled))
        });
        let devices = &self.bluetooth.devices;
        let list: Element<'_, Message> = if devices.is_empty() {
            hint("There are no paired devices.")
        } else {
            scrollable(column(devices.iter().map(|device| self.view_device(device)))).into()
        };
        container(column![container(title).center_y(TITLE), list])
            .padding(PADDING)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn view_device<'a>(&self, device: &'a Device) -> Element<'a, Message> {
        let state = match device.link {
            Link::Connected => "Connected",
            Link::Connecting => "Connecting...",
            Link::None if device.failed => "Could not connect. Is it on and near?",
            Link::None => "Not connected",
        };
        let name = text(&device.name).size(13).wrapping(text::Wrapping::None);
        let line = container(column![name, text(state).size(11)]).clip(true);
        button(container(line).center_y(Length::Fill))
            .padding(Padding::ZERO.horizontal(10.0))
            .width(Length::Fill)
            .height(ROW)
            .style(style::flat(device.link != Link::None))
            .on_press_maybe(self.bluetooth.enabled.then(|| Message::Bluetooth(click(device))))
            .into()
    }
}

fn click(device: &Device) -> Request {
    match device.link {
        Link::None => Request::Connect(device.id.clone()),
        Link::Connecting | Link::Connected => Request::Disconnect(device.id.clone()),
    }
}

fn symbol(color: &str, more: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M18 20 L44 44 L32 56 V8 L44 20 L18 44" fill="none" stroke="{color}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>{more}</svg>"##
    )
}

const DOTS: &str = r##"<circle cx="10" cy="32" r="4" fill="#1b1b1b"/><circle cx="54" cy="32" r="4" fill="#1b1b1b"/>"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn device(link: Link) -> Device {
        Device { id: "a".into(), name: "A".into(), link, failed: false }
    }

    #[test]
    fn a_click_connects_or_leaves() {
        assert!(matches!(click(&device(Link::None)), Request::Connect(_)));
        assert!(matches!(click(&device(Link::Connecting)), Request::Disconnect(_)));
        assert!(matches!(click(&device(Link::Connected)), Request::Disconnect(_)));
    }

    #[test]
    fn the_menu_stops_growing() {
        let height = |count| {
            let devices = vec![device(Link::None); count];
            BluetoothView::new(Bluetooth { enabled: true, devices }).menu_height()
        };
        assert_eq!(height(0), height(1));
        assert!(height(1) < height(2));
        assert_eq!(height(ROWS), height(50));
    }
}
