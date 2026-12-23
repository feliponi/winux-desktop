//! The panel with the wireless networks.

use iced::{Element, Length, widget::container, window::Id};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_ui::{
    network::{Form, NetworkView},
    style,
};

use crate::{
    app::{Bar, Message},
    layout::BAR,
};

const SIZE: (f32, f32) = (340.0, 440.0);
const GAP: f32 = 12.0;

/// The panel while it is open.
pub struct NetworkMenu {
    pub id: Id,
    pub bar: Id,
    pub form: Form,
}

impl NetworkMenu {
    pub fn new(bar: &Bar) -> Self {
        Self { id: Id::unique(), bar: bar.id, form: Form::default() }
    }

    pub fn height(bar: &Bar) -> f32 {
        SIZE.1.min(bar.screen_height - BAR - 2.0 * GAP).max(200.0)
    }

    pub fn settings(&self, bar: &Bar) -> NewLayerShellSettings {
        let height = Self::height(bar);
        NewLayerShellSettings {
            size: LayerSize::px(SIZE.0 as u32, height as u32),
            layer: Layer::Overlay,
            anchor: Anchor::Bottom | Anchor::Right,
            exclusive_zone: Some(0),
            margin: Some((0, GAP as i32, GAP as i32, 0)),
            // For the password. It closes when it loses the keyboard.
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::GlobalName(bar.screen),
            events_transparent: false,
            namespace: Some("winux-network".into()),
            blur_option: Default::default(),
        }
    }

    pub fn view<'a>(&'a self, view: &'a NetworkView) -> Element<'a, Message> {
        container(view.view(&self.form).map(Message::NetworkPanel))
            .padding(12)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}
