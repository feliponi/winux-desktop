//! Draws the state of the computer, beside the clock.

use iced::{
    Alignment, Element, Length, Padding,
    mouse::ScrollDelta,
    widget::{self, column, container, image, mouse_area, row, slider, space, text},
    window::Id,
};
use winux_system::{
    Battery,
    sound::{Device, Kind, Request, Sound},
};

use crate::{app::Message, icons, style, taskbar::entry};

/// Space that the battery takes in the taskbar.
pub const BATTERY: f32 = 70.0;
/// Space for the loudspeaker, the network and Bluetooth each.
pub const BUTTON: f32 = 38.0;
/// Width of the menus for sound and Bluetooth.
pub const MENU: f32 = 320.0;
const ROW: f32 = 34.0;
const SLIDER: f32 = 44.0;
const GAP: f32 = 8.0;
/// How far one notch of the wheel changes the volume, in percent.
const NOTCH: f32 = 2.0;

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

/// Sound devices and how they are drawn.
pub struct SoundView {
    pub sound: Sound,
    /// Muted, and then by loudness.
    speakers: [image::Handle; 5],
    microphones: [image::Handle; 2],
    /// Part of a percent that a touchpad has moved so far.
    scrolled: f32,
    /// The next movement in pixels is one already counted in lines.
    repeated: bool,
}

impl SoundView {
    pub fn new(sound: Sound) -> Self {
        let draw = |svg: String| icons::symbol(&svg).expect("the built-in symbol is valid");
        Self {
            sound,
            speakers: [None, Some(0), Some(1), Some(2), Some(3)].map(|waves| draw(speaker(waves))),
            microphones: [true, false].map(|muted| draw(microphone(muted))),
            scrolled: 0.0,
            repeated: false,
        }
    }

    fn symbol(&self, kind: Kind, device: &Device) -> image::Handle {
        let index = match (kind, device.muted, device.percent) {
            (_, true, _) => 0,
            (Kind::Input, ..) => 1,
            (Kind::Output, _, 0) => 1,
            (Kind::Output, _, percent) => 1 + usize::from(percent).div_ceil(34).min(3),
        };
        match kind {
            Kind::Output => self.speakers[index].clone(),
            Kind::Input => self.microphones[index].clone(),
        }
    }

    /// The loudspeaker in the taskbar, if there is something to control.
    pub fn view(&self, bar: Id, open: bool) -> Option<Element<'_, Message>> {
        let device = self.sound.chosen(Kind::Output)?;
        let button = button(&self.symbol(Kind::Output, device), open);
        let button = button.on_press(Message::SoundMenu(bar));
        Some(mouse_area(button).on_scroll(Message::ScrollVolume).into())
    }

    /// The change of the volume for a movement of the wheel, up being louder.
    ///
    /// The toolkit reports each notch of a wheel twice, in lines and then in pixels. Touchpads only
    /// move by pixels.
    pub fn scroll(&mut self, delta: ScrollDelta) -> i8 {
        let notches = match delta {
            ScrollDelta::Lines { y, .. } => {
                self.repeated = true;
                y
            }
            ScrollDelta::Pixels { .. } if std::mem::take(&mut self.repeated) => return 0,
            ScrollDelta::Pixels { y, .. } => y / 15.0,
        };
        self.scrolled += notches * NOTCH;
        let whole = self.scrolled.trunc();
        self.scrolled -= whole;
        whole as i8
    }

    pub fn menu_height(&self) -> f32 {
        let kinds = [Kind::Output, Kind::Input].map(|kind| self.sound.devices(kind).len());
        let used = kinds.into_iter().filter(|&count| count > 0);
        used.map(|count| SLIDER + count as f32 * ROW + GAP).sum::<f32>() + GAP
    }

    pub fn view_menu(&self) -> Element<'_, Message> {
        let kinds = [Kind::Output, Kind::Input].into_iter();
        let kinds = kinds.filter(|&kind| !self.sound.devices(kind).is_empty());
        container(column(kinds.map(|kind| self.view_kind(kind))))
            .padding(Padding::from([GAP, 6.0]))
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn view_kind(&self, kind: Kind) -> Element<'_, Message> {
        let level: Element<'_, Message> = match self.sound.chosen(kind) {
            Some(device) => {
                let symbol = image(self.symbol(kind, device)).width(22).height(22);
                let mute = widget::button(container(symbol).center(Length::Fill))
                    .padding(0)
                    .width(36)
                    .height(36)
                    .style(style::flat(false))
                    .on_press(Message::Sound(Request::ToggleMute(kind)));
                let level = slider(0..=100, device.percent.min(100), move |percent| {
                    Message::Sound(Request::SetVolume(kind, percent))
                })
                .style(style::level);
                row![mute, level, text(device.percent.to_string()).size(13).width(28)]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
            }
            None => space().into(),
        };
        let devices = self.sound.devices(kind).iter().map(|device| {
            let choose = Message::Sound(Request::Choose(kind, device.name.clone()));
            entry(device.label.clone(), choose, device.chosen)
        });
        column![container(level).center_y(SLIDER), column(devices), space().height(GAP),].into()
    }
}

/// With up to three waves, or crossed out.
fn speaker(waves: Option<usize>) -> String {
    let sound = match waves {
        None => CROSS.into(),
        Some(waves) => ["M40 24 Q45 32 40 40", "M46 18 Q55 32 46 46", "M52 12 Q65 32 52 52"]
            [..waves]
            .iter()
            .map(|wave| format!(r##"<path d="{wave}" {LINE}/>"##))
            .collect::<String>(),
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M6 25 H16 L31 12 V52 L16 39 H6 Z" {LINE}/>{sound}</svg>"##
    )
}

fn microphone(muted: bool) -> String {
    let cross = if muted { CROSS } else { "" };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<rect x="19" y="6" width="16" height="30" rx="8" {LINE}/>
<path d="M11 28 Q11 45 27 45 Q43 45 43 28 M27 45 V56 M17 56 H37" {LINE}/>{cross}</svg>"##
    )
}

const LINE: &str = r##"fill="none" stroke="#1b1b1b" stroke-width="4" stroke-linecap="round" stroke-linejoin="round""##;
pub const CROSS: &str = r##"<path d="M44 24 L60 40 M60 24 L44 40" stroke="#c42b1c" stroke-width="5" stroke-linecap="round"/>"##;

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
        SoundView::new(Sound::default());
    }

    #[test]
    fn a_notch_counts_once_and_small_movements_add_up() {
        let mut view = SoundView::new(Sound::default());
        assert_eq!(view.scroll(ScrollDelta::Lines { x: 0.0, y: 1.0 }), 2);
        assert_eq!(view.scroll(ScrollDelta::Pixels { x: 0.0, y: 15.0 }), 0);
        let small = ScrollDelta::Pixels { x: 0.0, y: -3.0 };
        let steps: Vec<_> = (0..5).map(|_| view.scroll(small)).collect();
        assert_eq!(steps.iter().sum::<i8>(), -2);
        assert_eq!(steps[0], 0);
    }

    #[test]
    fn louder_shows_more_waves() {
        let view = SoundView::new(Sound::default());
        let shown = |percent, muted| {
            let (name, label) = (String::new(), String::new());
            let device = Device { name, label, percent, muted, chosen: true };
            let symbol = view.symbol(Kind::Output, &device);
            view.speakers.iter().position(|other| *other == symbol)
        };
        let levels = [0, 1, 34, 35, 68, 69, 100, 150].map(|percent| shown(percent, false));
        assert_eq!(levels, [1, 2, 2, 3, 3, 4, 4, 4].map(Some));
        assert_eq!(shown(50, true), Some(0));
    }
}
