//! State of the interface and how it reacts to events.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use chrono::{DateTime, Local, Timelike};
use iced::{
    Element, Subscription, Task,
    futures::channel::mpsc::{UnboundedReceiver, unbounded},
    widget::image,
    window::{self, Id},
};
use iced_exwlshell::{
    reexport::{
        Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
    },
    shell::{ShellEvent, ShellReceiver},
    to_exwlshell_message,
};
use iced_runtime::{Action, task, window::Action as WindowAction};
use winux_apps::App;
use winux_config::Config;

use crate::{
    layout::BAR,
    taskbar::Popup,
    tasks::{self, Click, Item, Window},
    wayland::Control,
};

pub struct Shell {
    pub config: Config,
    config_path: Option<PathBuf>,
    control: Control,
    screens: ShellReceiver,
    pub apps: Vec<App>,
    pub icons: HashMap<String, image::Handle>,
    pub start_symbol: image::Handle,
    windows: Vec<Window>,
    /// What the taskbar shows; follows from the fields above.
    pub items: Vec<Item>,
    pub time: DateTime<Local>,
    /// One per screen.
    pub bars: Vec<Bar>,
    /// The open menu of the taskbar.
    pub popup: Option<Popup>,
}

pub struct Bar {
    /// The screen's number in the Wayland registry.
    screen: u32,
    pub id: Id,
    pub width: f32,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
pub enum Message {
    Windows(Vec<Window>),
    Apps(Vec<App>),
    /// An icon was loaded, by its name.
    Icon(String, image::Handle),
    Tick,
    Screen(ShellEvent),
    Surface(Id, window::Event),
    Start,
    /// Left click on a button of the taskbar on this surface, by position.
    Item(Id, usize),
    /// Right click.
    ItemMenu(Id, usize),
    Launch(String),
    Pin(String, bool),
    Activate(u64),
    Close(Vec<u64>),
}

impl Shell {
    pub fn new(
        config: Config,
        config_path: Option<PathBuf>,
        control: Control,
        windows: UnboundedReceiver<Vec<Window>>,
        screens: ShellReceiver,
    ) -> (Self, Task<Message>) {
        let shell = Self {
            config,
            config_path,
            control,
            screens,
            apps: Vec::new(),
            icons: HashMap::new(),
            start_symbol: crate::icons::start_symbol(),
            windows: Vec::new(),
            items: Vec::new(),
            time: Local::now(),
            bars: Vec::new(),
            popup: None,
        };
        let tasks = [Task::run(windows, Message::Windows), shell.load_apps(), next_minute()];
        (shell, Task::batch(tasks))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            self.screens.listen().map(Message::Screen),
            window::events().map(|(id, event)| Message::Surface(id, event)),
        ])
    }

    /// Finds applications and the icons not loaded yet, those in the taskbar first.
    fn load_apps(&self) -> Task<Message> {
        let (sender, receiver) = unbounded();
        let pinned = self.config.taskbar.pinned.clone();
        let mut loaded: Vec<String> = self.icons.keys().cloned().collect();
        std::thread::spawn(move || {
            let apps = winux_apps::load();
            if sender.unbounded_send(Message::Apps(apps.clone())).is_err() {
                return;
            }
            let theme = crate::icons::theme();
            let (first, rest): (Vec<_>, Vec<_>) =
                apps.iter().partition(|app| pinned.contains(&app.id));
            for name in first.into_iter().chain(rest).filter_map(|app| app.icon.as_ref()) {
                if loaded.contains(name) {
                    continue;
                }
                loaded.push(name.clone());
                if let Some(icon) = crate::icons::load(name, &theme)
                    && sender.unbounded_send(Message::Icon(name.clone(), icon)).is_err()
                {
                    return;
                }
            }
        });
        Task::stream(receiver)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Windows(windows) => {
                self.windows = windows;
                return self.refresh_items();
            }
            Message::Apps(apps) => {
                self.apps = apps;
                return self.refresh_items();
            }
            Message::Icon(name, icon) => {
                self.icons.insert(name, icon);
            }
            Message::Tick => {
                self.time = Local::now();
                return next_minute();
            }
            Message::Screen(event) => return self.on_screen(event),
            Message::Surface(id, event) => self.on_surface(id, &event),
            Message::Start => tracing::debug!("start"),
            Message::Item(bar, index) => return self.on_item(bar, index),
            Message::ItemMenu(bar, index) => return self.open_popup(bar, index, true),
            Message::Launch(id) => {
                if let Some(app) = self.app(&id) {
                    self.control.launch(app);
                }
                return self.close_popup();
            }
            Message::Pin(id, pinned) => {
                self.pin(id, pinned);
                return Task::batch([self.close_popup(), self.refresh_items()]);
            }
            Message::Activate(window) => {
                self.control.activate(window);
                return self.close_popup();
            }
            Message::Close(windows) => {
                for window in windows {
                    self.control.close(window);
                }
                return self.close_popup();
            }
            // The rest are requests to the toolkit, which never arrive here.
            _ => {}
        }
        Task::none()
    }

    pub fn view(&self, id: Id) -> Element<'_, Message> {
        if let Some(popup) = self.popup.as_ref().filter(|popup| popup.id == id) {
            self.view_popup(popup)
        } else if let Some(bar) = self.bars.iter().find(|bar| bar.id == id) {
            self.view_bar(bar)
        } else {
            iced::widget::space().into()
        }
    }

    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|app| app.id == id)
    }

    fn on_screen(&mut self, event: ShellEvent) -> Task<Message> {
        match event {
            ShellEvent::OutputAdded(info) if self.bars.iter().all(|bar| bar.screen != info.id) => {
                let id = Id::unique();
                self.bars.push(Bar { screen: info.id, id, width: 0.0 });
                let settings = NewLayerShellSettings {
                    size: LayerSize::fill_width(BAR as u32),
                    layer: Layer::Top,
                    anchor: Anchor::Bottom | Anchor::Left | Anchor::Right,
                    exclusive_zone: Some(BAR as i32),
                    margin: None,
                    // A click on the taskbar must not take the keyboard from the window.
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::GlobalName(info.id),
                    events_transparent: false,
                    namespace: Some("winux-taskbar".into()),
                    blur_option: Default::default(),
                };
                Task::done(Message::NewLayerShell { settings, id })
            }
            ShellEvent::OutputRemoved(info) => {
                let removed = self.bars.iter().position(|bar| bar.screen == info.id);
                removed.map_or_else(Task::none, |index| close(self.bars.remove(index).id))
            }
            _ => Task::none(),
        }
    }

    fn on_surface(&mut self, id: Id, event: &window::Event) {
        match event {
            window::Event::Opened { size, .. } | window::Event::Resized(size) => {
                if let Some(bar) = self.bars.iter_mut().find(|bar| bar.id == id) {
                    bar.width = size.width;
                }
            }
            window::Event::Closed if self.popup.as_ref().is_some_and(|popup| popup.id == id) => {
                self.popup = None;
            }
            _ => {}
        }
    }

    fn refresh_items(&mut self) -> Task<Message> {
        self.items = tasks::items(&self.config.taskbar.pinned, &self.apps, &self.windows);
        tracing::debug!(
            "taskbar items={:?}",
            self.items.iter().map(|item| (&item.id, item.windows.len())).collect::<Vec<_>>()
        );
        // The buttons may have moved away from under the menu, or its windows may be gone.
        let outdated = self.popup.as_ref().is_some_and(|popup| {
            self.items.get(popup.index).is_none_or(|item| {
                item.id != popup.item.id || item.windows.len() != popup.item.windows.len()
            })
        });
        if outdated { self.close_popup() } else { Task::none() }
    }

    fn on_item(&mut self, bar: Id, index: usize) -> Task<Message> {
        let Some(item) = self.items.get(index) else { return Task::none() };
        match item.click() {
            Click::Launch => return self.update(Message::Launch(item.id.clone())),
            Click::Activate(window) => self.control.activate(window),
            Click::Minimize(window) => self.control.minimize(window),
            Click::List => return self.open_popup(bar, index, false),
        }
        self.close_popup()
    }

    /// Opens a menu above a button, or closes it if it is the one that is open.
    fn open_popup(&mut self, bar: Id, index: usize, commands: bool) -> Task<Message> {
        let same =
            |popup: &Popup| (popup.bar, popup.index, popup.commands) == (bar, index, commands);
        let was_open = self.popup.as_ref().is_some_and(same);
        let close = self.close_popup();
        let bar = self.bars.iter().find(|other| other.id == bar);
        let (false, Some(bar), Some(item)) = (was_open, bar, self.items.get(index)) else {
            return close;
        };
        let popup = Popup { id: Id::unique(), bar: bar.id, index, commands, item: item.clone() };
        let settings = self.popup_settings(&popup, bar);
        let id = popup.id;
        self.popup = Some(popup);
        close.chain(Task::done(Message::NewPopUp { settings, id }))
    }

    fn close_popup(&mut self) -> Task<Message> {
        self.popup.take().map_or_else(Task::none, |popup| close(popup.id))
    }

    fn pin(&mut self, id: String, pinned: bool) {
        // Applications of the default settings that are not installed are not worth writing down.
        let apps = &self.apps;
        let list = &mut self.config.taskbar.pinned;
        list.retain(|other| *other != id && apps.iter().any(|app| app.id == *other));
        if pinned {
            list.push(id);
        }
        if let Some(path) = &self.config_path
            && let Err(err) = winux_config::save_pinned(path, list)
        {
            tracing::error!("could not save {}: {err}", path.display());
        }
    }
}

fn close(id: Id) -> Task<Message> {
    task::effect(Action::Window(WindowAction::Close(id)))
}

/// Reports the start of the next minute.
fn next_minute() -> Task<Message> {
    let now = Local::now();
    let elapsed = u64::from(now.second()) * 1000 + u64::from(now.timestamp_subsec_millis());
    let left = Duration::from_millis(60_010_u64.saturating_sub(elapsed));
    Task::perform(tokio::time::sleep(left), |()| Message::Tick)
}
