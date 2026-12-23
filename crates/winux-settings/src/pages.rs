//! What each page shows.

use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, column, container, image, row, scrollable, space, text, text_input},
};
use winux_config::{Alignment as BarAlignment, Color};
use winux_system::sound::Kind;
use winux_ui::{ROW, action, entry, hint, style, switch};

use crate::{Message, Page, Settings};

const TILE: (f32, f32) = (132.0, 82.0);
/// For the waves that are shown without a picture.
const COLORS: [[u8; 3]; 8] = [
    [0x1b, 0x3a, 0x5c],
    [0x1f, 0x5c, 0x55],
    [0x35, 0x55, 0x2c],
    [0x6b, 0x55, 0x1c],
    [0x7a, 0x35, 0x25],
    [0x6a, 0x2a, 0x4c],
    [0x45, 0x35, 0x70],
    [0x40, 0x45, 0x4c],
];

impl Settings {
    pub fn view_page(&self) -> Element<'_, Message> {
        match self.page {
            Page::Wallpaper => self.view_wallpaper(),
            Page::Taskbar => self.view_taskbar(),
            Page::Sound => self.view_sound(),
            Page::Network => match &self.network {
                Some(view) => card(view.view(&self.form).map(Message::Network)),
                None => hint("NetworkManager is not running."),
            },
            Page::Appearance => {
                let on = self.config.appearance.transparency;
                let about = "The taskbar, Start, menus and title bars let what is behind them shine through. \
                    Programs that draw their own title bar decide for themselves.";
                let switch = container(switch("Transparency", on, Message::Transparency));
                let about = text(about).size(12).color(style::FAINT);
                column![card(switch.padding(Padding::ZERO.vertical(8.0))), about].spacing(10).into()
            }
            Page::Weather => self.view_weather(),
            Page::About => {
                let facts = self.facts.iter().map(|(name, value)| {
                    let name = text(*name).color(style::FAINT).width(130);
                    row![name, text(value)].padding(6).into()
                });
                card(column(facts).width(Length::Fill))
            }
        }
    }

    fn view_wallpaper(&self) -> Element<'_, Message> {
        let current = &self.config.wallpaper;
        let colors = COLORS.map(|rgb| {
            let selected = current.image.is_none() && current.color == Color(rgb);
            let face = container(space().width(34).height(34)).style(style::swatch(rgb));
            tile(face.into(), selected, Message::Color(Color(rgb)))
        });
        let ready = !self.typed.trim().is_empty();
        let field = text_input("Path of a picture", &self.typed)
            .on_input(Message::Typed)
            .on_submit(Message::SubmitPath)
            .padding(8)
            .style(style::field);
        let path = row![field, action("Use", ready.then_some(Message::SubmitPath))].spacing(8);
        let shown = current
            .image
            .as_ref()
            .map(|path| text(format!("In use: {}", path.display())).size(12).color(style::FAINT));
        let pictures = self.pictures.iter().map(|(path, preview)| {
            let selected = current.image.as_ref() == Some(path);
            let face = image(preview.clone()).width(TILE.0).height(TILE.1);
            tile(face.into(), selected, Message::Image(path.clone()))
        });
        let content = column![text("Waves").size(15), row(colors).spacing(4)]
            .push(text("Picture").size(15))
            .push(shown)
            .push(path)
            .push(row(pictures).spacing(6).wrap())
            .spacing(10)
            .padding(Padding::ZERO.right(14.0));
        scrollable(content).height(Length::Fill).into()
    }

    fn view_taskbar(&self) -> Element<'_, Message> {
        let taskbar = &self.config.taskbar;
        let places = [(BarAlignment::Center, "In the middle"), (BarAlignment::Left, "At the left")];
        let places = places.map(|(place, label)| {
            entry(label.into(), Message::Align(place), place == taskbar.alignment)
        });
        // Those that are not installed are not in the taskbar either.
        let pinned = taskbar.pinned.iter().filter_map(|id| {
            let app = self.apps.iter().find(|app| app.id == *id)?;
            let unpin = button(text("Unpin"))
                .padding(Padding::from([5, 10]))
                .style(style::choice_button)
                .on_press(Message::Unpin(id.clone()));
            let line = row![text(&app.name).width(Length::Fill), unpin];
            let line = line.align_y(Alignment::Center).height(ROW + 4.0);
            Some(line.padding(Padding::ZERO.horizontal(12.0)).into())
        });
        let pinned: Vec<_> = pinned.collect();
        let pinned = if pinned.is_empty() {
            hint("Nothing is pinned. Use the right button on a program in the taskbar.")
        } else {
            column(pinned).into()
        };
        let content = column![
            text("Buttons").size(15),
            card(column(places)),
            text("Pinned programs").size(15),
            card(pinned)
        ];
        scrollable(content.spacing(10).padding(Padding::ZERO.right(14.0))).into()
    }

    fn view_weather(&self) -> Element<'_, Message> {
        let saved = self.config.weather.city.as_deref().unwrap_or_default();
        let typed = self.city.as_deref().unwrap_or(saved);
        let field = text_input("City, or city and country: Lisbon, Portugal", typed)
            .on_input(Message::City)
            .on_submit(Message::SubmitCity)
            .padding(8)
            .style(style::field);
        let changed = typed.trim() != saved;
        let line = row![field, action("Save", changed.then_some(Message::SubmitCity))].spacing(8);
        let about = "To ask for a forecast, open Start, write “weather for the weekend” or “previsão do \
            tempo” and press Enter. Only then is the name of the city sent to Open-Meteo.com, which also sees \
            your internet address, as every website does.";
        column![text("Your city").size(15), line, text(about).size(12).color(style::FAINT)]
            .spacing(10)
            .padding(Padding::ZERO.right(14.0))
            .into()
    }

    fn view_sound(&self) -> Element<'_, Message> {
        let Some(view) = &self.sound else { return hint("There is no sound server.") };
        let kinds = [(Kind::Output, "Output"), (Kind::Input, "Microphone")].into_iter();
        let kinds = kinds.filter(|(kind, _)| !view.sound.devices(*kind).is_empty());
        let parts = kinds.map(|(kind, title)| {
            let controls = card(view.view_kind(kind).map(Message::Sound));
            column![text(title).size(15), controls].spacing(10).into()
        });
        let content = column(parts).spacing(14).padding(Padding::ZERO.right(14.0));
        scrollable(content).into()
    }
}

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding(8).width(Length::Fill).style(style::card).into()
}

/// A picture or a color to choose.
fn tile(face: Element<'_, Message>, selected: bool, message: Message) -> Element<'_, Message> {
    let button = button(face).padding(0).style(style::bare).on_press(message);
    container(button).padding(4).style(style::choice(selected)).into()
}
