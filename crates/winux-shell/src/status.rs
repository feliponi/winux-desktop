//! Draws the state of the computer, beside the clock.

use iced::{
    Alignment, Element, Length, Padding,
    widget::{self, column, container, image, mouse_area, row, text},
    window::Id,
};
use winux_system::{Battery, sound::Kind};
use winux_ui::{
    ROW,
    sound::{SLIDER, SoundView},
    style,
};

use crate::{app::Message, icons};

/// Space that the battery takes in the taskbar.
pub const BATTERY: f32 = 70.0;
/// Space for the loudspeaker, the network, Bluetooth and the quick settings each.
pub const BUTTON: f32 = 38.0;
/// Width of the menus for sound and Bluetooth.
pub const MENU: f32 = 320.0;
const GAP: f32 = 8.0;

/// At this charge the battery turns red.
const LOW: u8 = 20;

pub struct BatteryView {
    percent: u8,
    symbol: image::Handle,
}

impl BatteryView {
    pub fn new(battery: Battery) -> Self {
        let symbol = icons::symbol(&symbol(battery)).expect("the built-in symbol is valid");
        Self { percent: battery.percent, symbol }
    }

    pub fn view(&self) -> Element<'_, Message> {
        row![
            image(self.symbol.clone()).width(26).height(26),
            text(format!("{}%", self.percent)).size(12)
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    }
}

/// A symbol of the taskbar that opens something.
pub fn button(symbol: &image::Handle, open: bool) -> widget::Button<'static, Message> {
    let symbol = image(symbol.clone()).width(22).height(22);
    widget::button(container(symbol).center(Length::Fill))
        .padding(0)
        .width(BUTTON)
        .height(36)
        .style(style::flat(open))
}

/// The loudspeaker in the taskbar, if there is something to control.
pub fn speaker(view: &SoundView, bar: Id, open: bool) -> Option<Element<'_, Message>> {
    let device = view.sound.chosen(Kind::Output)?;
    let button = button(&view.symbol(Kind::Output, device), open);
    let button = button.on_press(Message::SoundMenu(bar));
    Some(mouse_area(button).on_scroll(Message::ScrollVolume).into())
}

/// With many devices the menu has to be scrolled.
const HIGHEST: f32 = 480.0;

pub fn sound_menu_height(view: &SoundView) -> f32 {
    let kinds = [Kind::Output, Kind::Input].map(|kind| view.sound.devices(kind).len());
    let used = kinds.into_iter().filter(|&count| count > 0);
    let height = used.map(|count| SLIDER + count as f32 * ROW + GAP).sum::<f32>() + GAP;
    height.min(HIGHEST)
}

pub fn sound_menu(view: &SoundView) -> Element<'_, Message> {
    let kinds = [Kind::Output, Kind::Input].into_iter();
    let kinds = kinds.filter(|&kind| !view.sound.devices(kind).is_empty());
    let kinds = column(kinds.map(|kind| view.view_kind(kind).map(Message::Sound))).spacing(GAP);
    container(widget::scrollable(kinds))
        .padding(Padding::from([GAP, 6.0]))
        .style(style::menu)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn symbol(Battery { percent, plugged }: Battery) -> String {
    let fill = match (plugged, percent) {
        (true, _) => "#2e8b3d",
        (false, ..=LOW) => "#c42b1c",
        (false, _) => "#1b1b1b",
    };
    let bolt = if plugged {
        r##"<path d="M32 12 L18 34 H28 L24 52 L40 29 H30 Z" fill="#1b1b1b" stroke="#eef2f8" stroke-width="3" stroke-linejoin="round"/>"##
    } else {
        ""
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<rect x="4" y="18" width="50" height="28" rx="6" fill="none" stroke="#1b1b1b" stroke-width="4"/>
<rect x="57" y="26" width="5" height="12" rx="2" fill="#1b1b1b"/>
<rect x="9" y="23" width="{}" height="18" rx="2" fill="{fill}"/>
{bolt}
</svg>"##,
        f32::from(percent) * 0.4
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_can_be_drawn() {
        for percent in [0, 1, LOW, 21, 100] {
            for plugged in [false, true] {
                BatteryView::new(Battery { percent, plugged });
            }
        }
    }
}
