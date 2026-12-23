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

use winux_system::sound::Kind;
use winux_ui::{ROW, entry, style};

use crate::{
    app::{Bar, Message, Shell},
    bluetooth::BluetoothView,
    icons::SETTINGS,
    layout::{BAR, CLOCK, Slots},
    notifications,
    status::{self, BatteryView},
    tasks::Item,
};

const ICON: f32 = 28.0;
const MENU_WIDTH: f32 = 260.0;
const BAR_MENU_WIDTH: f32 = 160.0;
const MENU_PADDING: f32 = 6.0;

/// A menu above a button of the taskbar.
pub struct Popup {
    pub id: Id,
    pub bar: Id,
    pub menu: Menu,
}

pub enum Menu {
    /// For an application.
    Item(ItemMenu),
    Sound,
    Bluetooth,
    /// For the taskbar itself, opened at this place.
    Bar(f32),
}

pub struct ItemMenu {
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
        let battery = if self.battery.is_some() { status::BATTERY } else { 0.0 };
        let buttons = self.status_buttons().iter().filter(|&&shown| shown).count();
        CLOCK + battery + buttons as f32 * status::BUTTON
    }

    /// Which of these are shown, from the left: quick settings, Bluetooth, network, sound.
    fn status_buttons(&self) -> [bool; 4] {
        let sound = self.sound.as_ref().and_then(|view| view.sound.chosen(Kind::Output));
        let (bluetooth, network) = (self.bluetooth.is_some(), self.network.is_some());
        [self.has_quick(), bluetooth, network, sound.is_some()]
    }

    /// Where one of them is.
    fn status_left(&self, bar: &Bar, index: usize) -> f32 {
        let before = self.status_buttons()[..index].iter().filter(|&&shown| shown).count();
        (bar.width - self.status_width() + before as f32 * status::BUTTON).max(0.0)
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
        // Something new to read.
        let dot = self
            .notifications
            .has_unseen()
            .then(|| container(space().width(7).height(7)).style(style::dot));
        let part = |format| {
            text(self.time.format(format).to_string()).size(12).wrapping(text::Wrapping::None)
        };
        let clock = row![].push(dot).push(part("%H:%M")).push(part("%d/%m/%Y"));
        let clock = container(clock.spacing(8)).center_y(Length::Fill);
        let open = self.notifications.panel.as_ref().is_some_and(|panel| panel.bar == bar.id);
        let clock = button(clock)
            .padding(Padding::ZERO.horizontal(6.0))
            .height(BAR - 8.0)
            .style(style::flat(open))
            .on_press(Message::Notification(notifications::Action::Panel(bar.id)));
        let popup = self.popup.as_ref().filter(|popup| popup.bar == bar.id);
        let sound_open = popup.is_some_and(|popup| matches!(popup.menu, Menu::Sound));
        let bluetooth_open = popup.is_some_and(|popup| matches!(popup.menu, Menu::Bluetooth));
        let bluetooth = self.bluetooth.as_ref().map(|view| view.view(bar.id, bluetooth_open));
        let sound =
            self.sound.as_ref().and_then(|sound| status::speaker(sound, bar.id, sound_open));
        let network = self.network.as_ref().map(|network| {
            let open = self.network_menu.as_ref().is_some_and(|menu| menu.bar == bar.id);
            Element::from(
                status::button(network.symbol(), open).on_press(Message::NetworkMenu(bar.id)),
            )
        });
        let quick = self.has_quick().then(|| {
            let open = self.quick_menu.as_ref().is_some_and(|menu| menu.bar == bar.id);
            status::button(&self.symbols.panel, open).on_press(Message::QuickMenu(bar.id))
        });
        let status = row![]
            .push(row![].push(quick).push(bluetooth).push(network).push(sound))
            .push(self.battery.as_ref().map(BatteryView::view))
            .spacing(12)
            .align_y(Alignment::Center);
        let status = row![status, clock].spacing(6).align_y(Alignment::Center);
        let status = container(status)
            .align_right(Length::Fill)
            .center_y(Length::Fill)
            .padding(Padding::ZERO.right(8.0).left((bar.width - self.status_width()).max(0.0)));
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

    pub fn popup_height(&self, popup: &Popup) -> f32 {
        match &popup.menu {
            Menu::Item(menu) => {
                let rows =
                    if menu.commands { commands(menu).len() } else { menu.item.windows.len() };
                rows as f32 * ROW + 2.0 * MENU_PADDING
            }
            Menu::Bar(_) => ROW + 2.0 * MENU_PADDING,
            Menu::Sound => self.sound.as_ref().map_or(0.0, status::sound_menu_height),
            Menu::Bluetooth => self.bluetooth.as_ref().map_or(0.0, BluetoothView::menu_height),
        }
    }

    pub fn popup_settings(&self, popup: &Popup, bar: &Bar) -> IcedNewPopupSettings {
        let height = self.popup_height(popup);
        let (width, left, button) = match &popup.menu {
            Menu::Item(menu) => {
                let slots = self.slots(bar);
                (MENU_WIDTH, slots.left(menu.index + 1), slots.width)
            }
            // At the pointer, but not beyond the screen.
            Menu::Bar(x) => {
                let half = BAR_MENU_WIDTH / 2.0;
                (BAR_MENU_WIDTH, x.min(bar.width - half - 8.0).max(half + 8.0), 1.0)
            }
            Menu::Sound => (status::MENU, self.status_left(bar, 3), status::BUTTON),
            Menu::Bluetooth => (status::MENU, self.status_left(bar, 1), status::BUTTON),
        };
        IcedNewPopupSettings::new(
            bar.id,
            PixelSize::px(width as u32, (height as u32).max(1)),
            // A little above the bar.
            (left as i32, -6),
            PixelSize::px((button as u32).max(1), BAR as u32),
        )
        .anchor(PopupAnchor::Top)
        .gravity(PopupGravity::Top)
    }

    pub fn view_popup<'a>(&'a self, popup: &'a Popup) -> Element<'a, Message> {
        let popup = match &popup.menu {
            Menu::Item(menu) => menu,
            Menu::Bar(_) => {
                let settings = entry("Settings".into(), Message::Launch(SETTINGS.into()), false);
                return container(settings)
                    .padding(MENU_PADDING)
                    .style(style::menu)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into();
            }
            Menu::Sound => {
                return self.sound.as_ref().map_or_else(|| space().into(), status::sound_menu);
            }
            Menu::Bluetooth => {
                let view = self.bluetooth.as_ref().map(BluetoothView::view_menu);
                return view.unwrap_or_else(|| space().into());
            }
        };
        let name = self.app(&popup.item.id).map_or("Unknown program", |app| &app.name);
        let rows: Vec<Element<'a, Message>> = if popup.commands {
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
fn commands(popup: &ItemMenu) -> Vec<(Option<&'static str>, Message)> {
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
