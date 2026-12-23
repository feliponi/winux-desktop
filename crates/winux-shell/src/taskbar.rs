//! Draws the taskbar and its menus.

use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, column, container, image, mouse_area, row, space, stack, text},
    window::Id,
};
use iced_exwlshell::{
    actions::IcedNewPopupSettings,
    reexport::{PixelSize, PopupAnchor, PopupGravity},
};

use crate::{
    app::{Bar, Message, Shell},
    layout::{BAR, CLOCK, Slots},
    status::{self, BatteryView},
    style,
    tasks::Item,
};

const ICON: f32 = 28.0;
const ROW: f32 = 34.0;
const MENU_WIDTH: f32 = 260.0;
const MENU_PADDING: f32 = 6.0;

/// A menu above a button of the taskbar.
pub struct Popup {
    pub id: Id,
    pub bar: Id,
    /// Position of the button.
    pub index: usize,
    /// Commands for the application, instead of a list of its windows.
    pub commands: bool,
    pub item: Item,
}

impl Shell {
    fn slots(&self, bar: &Bar) -> Slots {
        // The first one is Start.
        Slots::new(
            bar.width,
            self.items.len() + 1,
            self.config.taskbar.alignment,
            self.status_width(),
        )
    }

    /// Width of the clock and what is beside it.
    fn status_width(&self) -> f32 {
        CLOCK + if self.battery.is_some() { status::BATTERY } else { 0.0 }
    }

    pub fn view_bar(&self, bar: &Bar) -> Element<'_, Message> {
        let slots = self.slots(bar);
        let open = self.start.as_ref().is_some_and(|start| start.bar == bar.id);
        let start = slot(image(self.start_symbol.clone()).width(24).into(), open, slots.width)
            .on_press(Message::Start(Some(bar.id)));
        let buttons = self.items.iter().enumerate().map(|(index, item)| {
            let size = ICON.min(slots.width - 8.0).max(0.0);
            let face = column![
                self.icon(&item.id, size),
                container(space().width(if item.active() { 16 } else { 6 }).height(3)).style(
                    style::filled(match (item.windows.len(), item.active()) {
                        (0, _) => iced::Color::TRANSPARENT,
                        (_, true) => style::ACCENT,
                        (_, false) => style::FAINT,
                    })
                )
            ]
            .spacing(3)
            .align_x(Alignment::Center);
            mouse_area(
                slot(face.into(), item.active(), slots.width)
                    .on_press(Message::Item(bar.id, index)),
            )
            .on_right_press(Message::ItemMenu(bar.id, index))
            .into()
        });
        let clock = column![
            text(self.time.format("%H:%M").to_string()).size(12),
            text(self.time.format("%d/%m/%Y").to_string()).size(12),
        ]
        .align_x(Alignment::End);
        let status = row![]
            .push(self.battery.as_ref().map(BatteryView::view))
            .push(clock)
            .spacing(14)
            .align_y(Alignment::Center);
        let status = container(status)
            .align_right(Length::Fill)
            .center_y(Length::Fill)
            .padding(Padding::ZERO.right(14.0).left((bar.width - self.status_width()).max(0.0)));
        let buttons = row![start].extend(buttons).align_y(Alignment::Center).height(Length::Fill);
        container(stack![
            status,
            container(buttons).padding(Padding::ZERO.left(slots.start)).height(Length::Fill)
        ])
        .style(style::bar)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// The icon of an application, or its first letter.
    pub fn icon(&self, id: &str, size: f32) -> Element<'_, Message> {
        let app = self.app(id);
        let icon = app.and_then(|app| self.icons.get(app.icon.as_ref()?));
        if let Some(icon) = icon {
            return image(icon.clone()).width(size).height(size).into();
        }
        let letter = app.map_or(id, |app| &app.name).chars().next().unwrap_or('?');
        container(
            text(letter.to_uppercase().to_string()).size(size * 0.6).color(iced::Color::WHITE),
        )
        .center(size)
        .style(|theme| container::Style {
            border: iced::Border { radius: 5.0.into(), ..Default::default() },
            ..style::filled(style::FAINT)(theme)
        })
        .into()
    }

    pub fn popup_settings(&self, popup: &Popup, bar: &Bar) -> IcedNewPopupSettings {
        let rows = if popup.commands { commands(popup).len() } else { popup.item.windows.len() };
        let height = rows as f32 * ROW + 2.0 * MENU_PADDING;
        let slots = self.slots(bar);
        IcedNewPopupSettings::new(
            bar.id,
            PixelSize::px(MENU_WIDTH as u32, height as u32),
            // A little above the bar.
            (slots.left(popup.index + 1) as i32, -6),
            PixelSize::px((slots.width as u32).max(1), BAR as u32),
        )
        .anchor(PopupAnchor::Top)
        .gravity(PopupGravity::Top)
    }

    pub fn view_popup(&self, popup: &Popup) -> Element<'_, Message> {
        let name = self.app(&popup.item.id).map_or("Unknown program", |app| &app.name);
        let rows: Vec<Element<'_, Message>> = if popup.commands {
            commands(popup)
                .into_iter()
                .map(|(label, message)| entry(label.unwrap_or(name).to_string(), message, false))
                .collect()
        } else {
            let windows = popup.item.windows.iter().map(|window| {
                let title = if window.title.is_empty() { name } else { &window.title };
                entry(title.to_string(), Message::Activate(window.id), window.active)
            });
            windows.collect()
        };
        container(column(rows))
            .padding(MENU_PADDING)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

/// The commands for an application. Without a label it is the application's name.
fn commands(popup: &Popup) -> Vec<(Option<&'static str>, Message)> {
    let item = &popup.item;
    let mut commands = Vec::new();
    if item.known {
        let label = if item.pinned { "Unpin from taskbar" } else { "Pin to taskbar" };
        commands.push((None, Message::Launch(item.id.clone())));
        commands.push((Some(label), Message::Pin(item.id.clone(), !item.pinned)));
    }
    if !item.windows.is_empty() {
        let label = if item.windows.len() == 1 { "Close window" } else { "Close all windows" };
        let windows = item.windows.iter().map(|window| window.id).collect();
        commands.push((Some(label), Message::Close(windows)));
    }
    commands
}

fn slot(face: Element<'_, Message>, selected: bool, width: f32) -> button::Button<'_, Message> {
    button(container(face).center(Length::Fill))
        .padding(0)
        .width(width)
        .height(BAR - 6.0)
        .style(style::flat(selected))
}

fn entry<'a>(label: String, message: Message, selected: bool) -> Element<'a, Message> {
    let label = text(label).size(13).wrapping(text::Wrapping::None);
    button(container(label).center_y(Length::Fill).clip(true))
        .padding(Padding::ZERO.horizontal(12.0))
        .width(Length::Fill)
        .height(ROW)
        .style(style::flat(selected))
        .on_press(message)
        .into()
}
