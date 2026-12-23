//! Volume and the devices for sound.

use iced::{
    Alignment, Element, Length,
    mouse::ScrollDelta,
    widget::{button, column, container, image, row, slider, space, text},
};
use winux_system::sound::{Device, Kind, Request, Sound};

use crate::{CROSS, entry, style, symbol};

/// Height of the volume.
pub const SLIDER: f32 = 44.0;
/// How far one notch of the wheel changes the volume, in percent.
const NOTCH: f32 = 2.0;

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
        let draw = |svg: String| symbol(&svg).expect("the built-in symbol is valid");
        Self {
            sound,
            speakers: [None, Some(0), Some(1), Some(2), Some(3)].map(|waves| draw(speaker(waves))),
            microphones: [true, false].map(|muted| draw(microphone(muted))),
            scrolled: 0.0,
            repeated: false,
        }
    }

    pub fn symbol(&self, kind: Kind, device: &Device) -> image::Handle {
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

    /// A button to mute the device in use, and its volume.
    pub fn view_level(&self, kind: Kind) -> Option<Element<'_, Request>> {
        let device = self.sound.chosen(kind)?;
        let symbol = image(self.symbol(kind, device)).width(22).height(22);
        let mute = button(container(symbol).center(Length::Fill))
            .padding(0)
            .width(36)
            .height(36)
            .style(style::flat(false))
            .on_press(Request::ToggleMute(kind));
        let level = slider(0..=100, device.percent.min(100), move |percent| {
            Request::SetVolume(kind, percent)
        })
        .style(style::level);
        let row = row![mute, level, text(device.percent.to_string()).size(13).width(28)];
        Some(row.spacing(8).align_y(Alignment::Center).into())
    }

    /// The volume and the devices to choose from.
    pub fn view_kind(&self, kind: Kind) -> Element<'_, Request> {
        let level = self.view_level(kind).unwrap_or_else(|| space().into());
        let devices = self.sound.devices(kind).iter().map(|device| {
            let choose = Request::Choose(kind, device.name.clone());
            entry(device.label.clone(), choose, device.chosen)
        });
        column![container(level).center_y(SLIDER), column(devices)].into()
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

#[cfg(test)]
mod tests {
    use super::*;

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
