//! Notifications: banners in the corner, and a panel with those that are still open.

use std::{sync::mpsc, time::Duration};

use chrono::{DateTime, Local};
use iced::{
    Alignment, Element, Length, Padding, Task,
    futures::channel::mpsc::{UnboundedSender, unbounded},
    widget::{button, column, container, image, mouse_area, row, scrollable, space, text},
    window::Id,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_system::notifications::{Event, Icon, Notification, Request};

use winux_ui::{hint, style, switch};

use crate::{
    app::{Bar, Message, Shell, close},
    icons,
    layout::BAR,
    network::NetworkMenu,
};

const WIDTH: f32 = 360.0;
const HEIGHT: f32 = 560.0;
const MARGIN: f32 = 12.0;
const BANNER: f32 = 124.0;
const GAP: f32 = 8.0;
/// So many banners are shown at once.
const BANNERS: usize = 3;
/// The oldest are forgotten when there are more.
const KEPT: usize = 50;
/// How much longer a banner stays that the pointer was on.
const HOVERED: Duration = Duration::from_secs(2);

pub struct Notifications {
    /// Draws pictures away from the interface's thread: files and icon themes may be slow.
    painter: mpsc::SyncSender<Work>,
    /// How many there were so far.
    count: u64,
    /// The latest first.
    entries: Vec<Entry>,
    banners: Vec<Banner>,
    /// Do not disturb: only the critical ones get a banner.
    pub quiet: bool,
    pub panel: Option<Panel>,
}

/// Pictures that wait to be drawn. With more, some notifications go without.
const WAITING: usize = 16;

struct Work {
    id: u32,
    entry: u64,
    icon: Icon,
    fallback: Option<String>,
    done: UnboundedSender<Message>,
}

fn paint(work: mpsc::Receiver<Work>) {
    let mut theme = None;
    for Work { id, entry, icon, fallback, done } in work {
        let mut load = |name: String| icons::load(&name, theme.get_or_insert_with(icons::theme));
        let found = match icon {
            Icon::Picture { width, height, pixels } => icons::from_pixels(width, height, pixels),
            Icon::Named(name) => load(name),
            Icon::None => None,
        };
        if let Some(icon) = found.or_else(|| fallback.and_then(load)) {
            let _ = done.unbounded_send(Message::Notification(Action::Icon(id, entry, icon)));
        }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        let (painter, work) = mpsc::sync_channel(WAITING);
        let thread = std::thread::Builder::new().name("pictures".into());
        if let Err(err) = thread.spawn(move || paint(work)) {
            tracing::warn!("notifications will have no pictures: {err}");
        }
        let (entries, banners) = (Vec::new(), Vec::new());
        Self { painter, count: 0, entries, banners, quiet: false, panel: None }
    }
}

struct Entry {
    /// Tells it from an earlier one with the same id.
    number: u64,
    notification: Notification,
    icon: Option<image::Handle>,
    time: DateTime<Local>,
    seen: bool,
}

struct Banner {
    surface: Id,
    bar: Id,
    notification: u32,
    /// Its distance from the lowest place.
    above: f32,
    hovered: bool,
    /// Counts new texts, each of which starts the time anew.
    version: u32,
}

/// The panel while it is open.
pub struct Panel {
    pub id: Id,
    pub bar: Id,
}

#[derive(Debug, Clone)]
pub enum Action {
    /// The notification itself was clicked.
    Press(u32),
    /// One of its buttons.
    Button(u32, String),
    Dismiss(u32),
    Clear,
    /// A picture for the notification with this id and number.
    Icon(u32, u64, image::Handle),
    /// The time of a banner is over, unless it has a newer version.
    Timeout(Id, u32),
    Hover(Id, bool),
    Quiet(bool),
    /// Opens or closes the panel.
    Panel(Id),
}

impl Notifications {
    fn find(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.notification.id == id)
    }

    pub fn has_unseen(&self) -> bool {
        self.entries.iter().any(|entry| !entry.seen)
    }

    /// Whether a surface belongs to one of the banners.
    pub fn has_banner(&self, surface: Id) -> bool {
        self.banners.iter().any(|banner| banner.surface == surface)
    }

    pub fn is_panel(&self, surface: Id) -> bool {
        self.panel.as_ref().is_some_and(|panel| panel.id == surface)
    }

    /// Forgets a notification and returns the surface of its banner.
    fn remove(&mut self, id: u32) -> Option<Id> {
        self.entries.retain(|entry| entry.notification.id != id);
        self.take_banner(id)
    }

    fn take_banner(&mut self, id: u32) -> Option<Id> {
        let index = self.banners.iter().position(|banner| banner.notification == id)?;
        Some(self.banners.remove(index).surface)
    }

    /// The lowest free place for one more banner that is at least this high.
    fn place(&self, lowest: f32) -> f32 {
        let step = BANNER + GAP;
        let mut taken: Vec<_> = self.banners.iter().map(|banner| banner.above).collect();
        taken.sort_by(f32::total_cmp);
        taken.into_iter().fold(lowest, |place, other| {
            if (place - other).abs() < step { other + step } else { place }
        })
    }

    /// The notification that has to give up its banner for another.
    fn loser(&self) -> Option<u32> {
        if self.banners.len() < BANNERS {
            return None;
        }
        let critical = |banner: &&Banner| {
            self.find(banner.notification).is_some_and(|entry| entry.notification.critical)
        };
        // They are in the order of their appearance.
        let oldest = self.banners.iter().find(|banner| !critical(banner));
        let oldest = oldest.unwrap_or(&self.banners[0]);
        Some(oldest.notification)
    }
}

impl Shell {
    pub fn on_notification(&mut self, event: Event) -> Task<Message> {
        let mut notification = match event {
            Event::Show(notification) => notification,
            Event::Withdraw(id) => return close_all(self.notifications.remove(id)),
        };
        let id = notification.id;
        let center = &mut self.notifications;
        let wants_banner = center.panel.is_none() && (!center.quiet || notification.critical);
        if notification.transient && !wants_banner && center.panel.is_none() {
            // Nobody will ever see it.
            self.system.notification(Request::Expire(id));
            return close_all(self.notifications.remove(id));
        }
        let duration = (!notification.critical).then_some(notification.duration);
        let icon = self.notification_icon(&mut notification);
        let bar = self.bars.first();
        let lowest = bar.map_or(0.0, |bar| self.used_corner(bar));
        let center = &mut self.notifications;
        let number = center.count;
        center.entries.retain(|entry| entry.notification.id != id);
        let (time, seen) = (Local::now(), center.panel.is_some());
        center.entries.insert(0, Entry { number, notification, icon: None, time, seen });
        let mut tasks = vec![icon];
        while center.entries.len() > KEPT {
            let oldest = center.entries.last().expect("there are many").notification.id;
            tasks.push(close_all(center.remove(oldest)));
            self.system.notification(Request::Expire(oldest));
        }
        if !wants_banner {
            tasks.push(close_all(center.take_banner(id)));
            return Task::batch(tasks);
        }
        if let Some(banner) = center.banners.iter_mut().find(|it| it.notification == id) {
            banner.version += 1;
            tasks.push(timeout(banner.surface, banner.version, duration));
            return Task::batch(tasks);
        }
        let Some(bar) = bar else { return Task::batch(tasks) };
        if let Some(loser) = center.loser() {
            tasks.push(close_all(center.take_banner(loser)));
            if center.find(loser).is_some_and(|entry| entry.notification.transient) {
                center.remove(loser);
                self.system.notification(Request::Expire(loser));
            }
        }
        let above = center.place(lowest);
        if above + BANNER + 2.0 * MARGIN > bar.screen_height - BAR {
            // No room, so it waits in the list.
            return Task::batch(tasks);
        }
        let surface = Id::unique();
        let banner =
            Banner { surface, bar: bar.id, notification: id, above, hovered: false, version: 0 };
        center.banners.push(banner);
        let settings = settings(bar, BANNER, above, KeyboardInteractivity::None);
        tasks.push(Task::done(Message::NewLayerShell { settings, id: surface }));
        tasks.push(timeout(surface, 0, duration));
        Task::batch(tasks)
    }

    pub fn on_notification_action(&mut self, action: Action) -> Task<Message> {
        let center = &mut self.notifications;
        match action {
            Action::Press(id) => {
                if center.find(id).is_some_and(|entry| entry.notification.has_default) {
                    return self.invoke(id, "default".into());
                }
                if let Some(entry) = center.entries.iter_mut().find(|it| it.notification.id == id) {
                    entry.seen = true;
                }
                close_all(center.take_banner(id))
            }
            Action::Button(id, key) => self.invoke(id, key),
            Action::Dismiss(id) => {
                self.system.notification(Request::Dismiss(id));
                close_all(center.remove(id))
            }
            Action::Clear => {
                for entry in center.entries.drain(..) {
                    self.system.notification(Request::Dismiss(entry.notification.id));
                }
                close_all(center.banners.drain(..).map(|banner| banner.surface))
            }
            Action::Icon(id, number, icon) => {
                let same = |it: &&mut Entry| it.notification.id == id && it.number == number;
                if let Some(entry) = center.entries.iter_mut().find(same) {
                    entry.icon = Some(icon);
                }
                Task::none()
            }
            Action::Timeout(surface, version) => {
                let banner = center.banners.iter().find(|banner| banner.surface == surface);
                let Some(banner) = banner.filter(|banner| banner.version == version) else {
                    return Task::none();
                };
                if banner.hovered {
                    return timeout(surface, version, Some(HOVERED));
                }
                let id = banner.notification;
                if center.find(id).is_some_and(|entry| entry.notification.transient) {
                    self.system.notification(Request::Expire(id));
                    return close_all(center.remove(id));
                }
                close_all(center.take_banner(id))
            }
            Action::Hover(surface, hovered) => {
                if let Some(banner) = center.banners.iter_mut().find(|it| it.surface == surface) {
                    banner.hovered = hovered;
                }
                Task::none()
            }
            Action::Quiet(quiet) => {
                center.quiet = quiet;
                Task::none()
            }
            Action::Panel(bar) => self.toggle_notifications(bar),
        }
    }

    /// Tells the program what the user chose, and lets it come to the front.
    fn invoke(&mut self, id: u32, action: String) -> Task<Message> {
        let requests = self.system.notifications();
        let resident = self.notifications.find(id).is_some_and(|entry| entry.notification.resident);
        self.control.with_token(move |token| {
            let _ = requests.send(Request::Invoke { id, action: action.clone(), token });
            if !resident {
                let _ = requests.send(Request::Dismiss(id));
            }
        });
        let banner = if resident {
            self.notifications.take_banner(id)
        } else {
            self.notifications.remove(id)
        };
        Task::batch([close_all(banner), self.close_notifications()])
    }

    /// Takes the picture out of a notification and has it drawn.
    fn notification_icon(&mut self, notification: &mut Notification) -> Task<Message> {
        let entry = notification.desktop_entry.as_deref().and_then(|entry| self.app(entry));
        let app = entry.or_else(|| {
            self.apps.iter().find(|app| app.name.eq_ignore_ascii_case(&notification.app))
        });
        let fallback = app.and_then(|app| app.icon.clone());
        let icon = std::mem::replace(&mut notification.icon, Icon::None);
        let center = &mut self.notifications;
        center.count += 1;
        let (done, receiver) = unbounded();
        let work = Work { id: notification.id, entry: center.count, icon, fallback, done };
        if center.painter.try_send(work).is_err() {
            tracing::debug!("too many pictures at once");
        }
        Task::stream(receiver)
    }

    /// How much of the corner a panel or menu takes. Banners must not cover it.
    fn used_corner(&self, bar: &Bar) -> f32 {
        let height = if let Some(popup) = self.popup.as_ref().filter(|it| it.bar == bar.id) {
            self.popup_height(popup)
        } else if self.quick_menu.as_ref().is_some_and(|menu| menu.bar == bar.id) {
            self.quick_height()
        } else if self.network_menu.as_ref().is_some_and(|menu| menu.bar == bar.id) {
            NetworkMenu::height(bar)
        } else {
            return 0.0;
        };
        height + GAP
    }

    fn toggle_notifications(&mut self, bar: Id) -> Task<Message> {
        let was_open = self.notifications.panel.is_some();
        let closing = self.close_menus();
        let bar = self.bars.iter().find(|other| other.id == bar);
        let (false, Some(bar)) = (was_open, bar) else { return closing };
        let id = Id::unique();
        let height = HEIGHT.min(bar.screen_height - BAR - 2.0 * MARGIN).max(200.0);
        let settings = settings(bar, height, 0.0, KeyboardInteractivity::OnDemand);
        self.notifications.panel = Some(Panel { id, bar: bar.id });
        for entry in &mut self.notifications.entries {
            entry.seen = true;
        }
        // They would cover the panel, which shows the same.
        let banners = close_all(self.notifications.banners.drain(..).map(|it| it.surface));
        let open = Task::done(Message::NewLayerShell { settings, id });
        Task::batch([closing, banners]).chain(open)
    }

    pub fn close_notifications(&mut self) -> Task<Message> {
        close_all(self.notifications.panel.take().map(|panel| panel.id))
    }

    /// The screen of a taskbar is gone.
    pub fn forget_notifications_on(&mut self, bar: Id) -> Task<Message> {
        let center = &mut self.notifications;
        let banners: Vec<_> = center.banners.extract_if(.., |banner| banner.bar == bar).collect();
        let panel = center.panel.take_if(|panel| panel.bar == bar).map(|panel| panel.id);
        close_all(banners.into_iter().map(|banner| banner.surface).chain(panel))
    }

    /// A surface was closed from outside.
    pub fn on_notification_closed(&mut self, surface: Id) {
        self.notifications.banners.retain(|banner| banner.surface != surface);
        self.notifications.panel.take_if(|panel| panel.id == surface);
    }

    pub fn view_banner(&self, surface: Id) -> Option<Element<'_, Message>> {
        let banner = self.notifications.banners.iter().find(|it| it.surface == surface)?;
        let entry = self.notifications.find(banner.notification)?;
        let card = container(self.view_entry(entry))
            .padding(12)
            .clip(true)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill);
        let hover = move |on| Message::Notification(Action::Hover(surface, on));
        Some(mouse_area(card).on_enter(hover(true)).on_exit(hover(false)).into())
    }

    pub fn view_notifications(&self) -> Element<'_, Message> {
        let center = &self.notifications;
        let quiet = switch("Do not disturb", center.quiet, |quiet| {
            Message::Notification(Action::Quiet(quiet))
        });
        let clear = (!center.entries.is_empty()).then(|| {
            button(text("Clear all"))
                .padding(Padding::from([5, 10]))
                .style(style::flat(false))
                .on_press(Message::Notification(Action::Clear))
        });
        let title = row![text("Notifications").size(15), space().width(Length::Fill)]
            .push(clear)
            .height(30)
            .align_y(Alignment::Center)
            .padding(Padding::ZERO.horizontal(10.0));
        let list: Element<'_, Message> = if center.entries.is_empty() {
            hint("Nothing new.")
        } else {
            let entries = center.entries.iter().map(|entry| {
                container(self.view_entry(entry))
                    .padding(10)
                    .style(style::tile(false))
                    .width(Length::Fill)
                    .into()
            });
            scrollable(column(entries).spacing(GAP)).height(Length::Fill).into()
        };
        container(column![title, quiet, list].spacing(10))
            .padding(12)
            .style(style::menu)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn view_entry<'a>(&'a self, entry: &'a Entry) -> Element<'a, Message> {
        let notification = &entry.notification;
        let id = notification.id;
        let line = |label: &'a str| text(label).wrapping(text::Wrapping::None);
        let app = if notification.app.is_empty() { "Unknown program" } else { &notification.app };
        let dismiss = button(text("×").size(15))
            .padding(Padding::from([0, 6]))
            .style(style::flat(false))
            .on_press(Message::Notification(Action::Dismiss(id)));
        let head = row![
            container(line(app).size(11).color(style::FAINT)).width(Length::Fill).clip(true),
            text(entry.time.format("%H:%M").to_string()).size(11).color(style::FAINT),
            dismiss
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let body = (!notification.body.is_empty()).then(|| {
            let lines = if notification.actions.is_empty() { 3.0 } else { 1.0 };
            container(text(&notification.body).size(12)).max_height(lines * 17.0).clip(true)
        });
        let words = column![container(line(&notification.title).size(13)).clip(true)].push(body);
        let picture = entry.icon.clone().map(|icon| image(icon).width(32).height(32));
        let content = row![].push(picture).push(words.width(Length::Fill)).spacing(10);
        let content = button(content)
            .padding(0)
            .width(Length::Fill)
            .style(style::bare)
            .on_press(Message::Notification(Action::Press(id)));
        let buttons = notification.actions.iter().take(3).map(|(key, label)| {
            let label = container(line(label).size(12)).center_x(Length::Fill).clip(true);
            button(label)
                .padding(Padding::from([4, 8]))
                .width(Length::Fill)
                .style(style::choice_button)
                .on_press(Message::Notification(Action::Button(id, key.clone())))
                .into()
        });
        let buttons = (!notification.actions.is_empty()).then(|| row(buttons).spacing(6));
        column![head, content].push(buttons).spacing(4).into()
    }
}

/// A surface in the corner, some distance above the lowest place.
fn settings(
    bar: &Bar,
    height: f32,
    above: f32,
    keyboard: KeyboardInteractivity,
) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: LayerSize::px(WIDTH as u32, height as u32),
        layer: Layer::Overlay,
        anchor: Anchor::Bottom | Anchor::Right,
        exclusive_zone: Some(0),
        margin: Some((0, MARGIN as i32, (MARGIN + above) as i32, 0)),
        keyboard_interactivity: keyboard,
        output_option: OutputOption::GlobalName(bar.screen),
        events_transparent: false,
        namespace: Some("winux-notifications".into()),
        blur_option: Default::default(),
    }
}

fn close_all(surfaces: impl IntoIterator<Item = Id>) -> Task<Message> {
    Task::batch(surfaces.into_iter().map(close))
}

/// Without a duration it stays until the user has seen it.
fn timeout(surface: Id, version: u32, duration: Option<Duration>) -> Task<Message> {
    let Some(duration) = duration else { return Task::none() };
    Task::perform(tokio::time::sleep(duration), move |()| {
        Message::Notification(Action::Timeout(surface, version))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn center(critical: &[bool]) -> Notifications {
        let mut center = Notifications::default();
        for (index, &critical) in critical.iter().enumerate() {
            let id = index as u32 + 1;
            let notification = Notification {
                id,
                app: String::new(),
                desktop_entry: None,
                title: String::new(),
                body: String::new(),
                icon: Icon::None,
                actions: Vec::new(),
                has_default: false,
                critical,
                transient: false,
                resident: false,
                duration: Duration::ZERO,
            };
            let entry =
                Entry { number: 0, notification, icon: None, time: Local::now(), seen: false };
            center.entries.insert(0, entry);
            let (surface, bar) = (Id::unique(), Id::unique());
            let (above, hovered, version) = (index as f32 * (BANNER + GAP), false, 0);
            center.banners.push(Banner { surface, bar, notification: id, above, hovered, version });
        }
        center
    }

    #[test]
    fn a_new_banner_takes_a_free_place_or_that_of_the_oldest() {
        let step = BANNER + GAP;
        assert_eq!((center(&[]).loser(), center(&[]).place(0.0)), (None, 0.0));
        let mut some = center(&[false, false, false]);
        assert_eq!(some.loser(), Some(1));
        some.remove(2);
        assert_eq!((some.loser(), some.place(0.0)), (None, step));
        assert_eq!(center(&[true, false, true]).loser(), Some(2));
        assert_eq!(center(&[true, true, true]).loser(), Some(1));
    }

    #[test]
    fn a_new_banner_stays_above_an_open_panel() {
        let step = BANNER + GAP;
        assert_eq!(center(&[]).place(300.0), 300.0);
        // The second banner is partly behind the panel and partly above.
        assert_eq!(center(&[false, false]).place(200.0), 2.0 * step);
    }

    #[test]
    fn removing_forgets_the_entry_and_its_banner() {
        let mut center = center(&[false, false]);
        assert!(center.has_unseen());
        assert!(center.remove(1).is_some());
        assert!(center.remove(1).is_none());
        assert_eq!((center.entries.len(), center.banners.len()), (1, 1));
    }
}
