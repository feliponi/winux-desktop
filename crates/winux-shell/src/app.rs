//! State of the interface and how it reacts to events.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use chrono::{DateTime, Local, Timelike};
use iced::{
    Element, Subscription, Task,
    futures::channel::mpsc::{UnboundedReceiver, unbounded},
    keyboard::{self, key::Named},
    mouse,
    widget::{image, operation, scrollable::AbsoluteOffset},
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
use winux_config::{Alignment, Config};
use winux_system::{
    System, Update,
    bluetooth::{self, Bluetooth},
    network::{self, Network},
    sound::{Kind, Request, Sound},
};

use winux_ui::{network::NetworkView, sound::SoundView, style};

use crate::{
    assistant::{self, Next, Request as Question, Skies},
    bluetooth::BluetoothView,
    icons::SETTINGS,
    layout::BAR,
    network::NetworkMenu,
    notifications::{Action as NotificationAction, Notifications},
    quick::{self, QuickMenu, Symbols},
    recent,
    start::{self, Start},
    status::{self, BatteryView},
    switcher::Switcher,
    taskbar::{ItemMenu, Menu, Popup},
    tasks::{self, Click, Item, Window},
    wayland::Control,
};

/// How far a key changes the brightness or the volume, in percent.
const STEP: i8 = 5;

pub struct Shell {
    pub config: Config,
    config_path: Option<PathBuf>,
    pub control: Control,
    screens: ShellReceiver,
    pub apps: Vec<App>,
    pub icons: HashMap<String, image::Handle>,
    pub start_symbol: image::Handle,
    windows: Vec<Window>,
    /// What the taskbar shows; follows from the fields above.
    pub items: Vec<Item>,
    pub time: DateTime<Local>,
    pub system: System,
    pub battery: Option<BatteryView>,
    pub sound: Option<SoundView>,
    pub brightness: Option<u8>,
    pub symbols: Symbols,
    pub skies: Skies,
    /// Tells the styles whether surfaces are transparent.
    pub theme: iced::Theme,
    pub quick_menu: Option<QuickMenu>,
    pub notifications: Notifications,
    pub bluetooth: Option<BluetoothView>,
    pub network: Option<NetworkView>,
    pub network_menu: Option<NetworkMenu>,
    /// One per screen.
    pub bars: Vec<Bar>,
    /// The open menu of the taskbar.
    pub popup: Option<Popup>,
    pub start: Option<Start>,
    switcher: Option<Switcher>,
    /// Ids of the programs started last, the latest first.
    pub recent: Vec<String>,
    recent_path: Option<PathBuf>,
}

pub struct Bar {
    /// The screen's number in the Wayland registry.
    pub screen: u32,
    /// The screen's name, as the compositor calls it.
    output: Option<String>,
    pub id: Id,
    pub width: f32,
    pub screen_height: f32,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
pub enum Message {
    /// The settings file was changed.
    Config(Config),
    Windows(Vec<Window>),
    Apps(Vec<App>),
    /// An icon was loaded, by its name.
    Icon(String, image::Handle),
    Tick,
    System(Update),
    Sound(Request),
    /// The slider for the screen was moved.
    Brightness(u8),
    /// The symbol of the quick settings in this taskbar was clicked.
    QuickMenu(Id),
    Notification(NotificationAction),
    Bluetooth(bluetooth::Request),
    /// The Bluetooth symbol in this taskbar was clicked.
    BluetoothMenu(Id),
    Network(network::Request),
    /// The network symbol in this taskbar was clicked.
    NetworkMenu(Id),
    NetworkPanel(winux_ui::network::Message),
    ScrollVolume(mouse::ScrollDelta),
    /// The loudspeaker in this taskbar was clicked.
    SoundMenu(Id),
    Screen(ShellEvent),
    Surface(Id, window::Event),
    Compositor(winux_ipc::Event),
    /// Opens or closes the Start menu, on the screen of this taskbar if there is one.
    Start(Option<Id>),
    /// The text in the search field changed.
    Search(String),
    /// A key that is not for the search field.
    Key(Id, Named),
    /// A mouse button was released on a surface.
    Clicked(Id),
    Scrolled(f32),
    /// The request in the search field was clicked.
    Ask,
    /// The text in the field for the city changed.
    City(String),
    /// With the city, if the user was asked for it.
    Answer(Option<String>, winux_assistant::weather::Answer),
    /// Left click on a button of the taskbar on this surface, by position.
    Item(Id, usize),
    /// Right click.
    ItemMenu(Id, usize),
    /// Right click elsewhere, this far from the left.
    BarMenu(Id, f32),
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
        (system, updates): (System, UnboundedReceiver<Update>),
    ) -> (Self, Task<Message>) {
        let recent_path = recent::default_path();
        let shell = Self {
            theme: style::theme(config.appearance.transparency),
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
            system,
            battery: None,
            sound: None,
            brightness: None,
            symbols: Symbols::new(),
            skies: Skies::new(),
            quick_menu: None,
            notifications: Notifications::default(),
            bluetooth: None,
            network: None,
            network_menu: None,
            bars: Vec::new(),
            popup: None,
            start: None,
            switcher: None,
            recent: recent_path.as_deref().map(recent::load).unwrap_or_default(),
            recent_path,
        };
        let tasks = [
            Task::run(windows, Message::Windows),
            Task::run(updates, Message::System),
            shell.load_apps(),
            next_minute(),
            compositor(),
            follow_settings(shell.config_path.clone(), shell.config.clone()),
        ];
        (shell, Task::batch(tasks))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            self.screens.listen().map(Message::Screen),
            window::events().map(|(id, event)| Message::Surface(id, event)),
            iced::event::listen_with(right_click),
            if self.start.is_some()
                || self.network_menu.is_some()
                || self.quick_menu.is_some()
                || self.notifications.panel.is_some()
            {
                iced::event::listen_with(menu_input)
            } else {
                Subscription::none()
            },
        ])
    }

    /// Finds applications and the icons not loaded yet, those in the taskbar first.
    fn load_apps(&self) -> Task<Message> {
        let (sender, receiver) = unbounded();
        let pinned = self.config.taskbar.pinned.clone();
        let mut loaded: Vec<String> = self.icons.keys().cloned().collect();
        std::thread::spawn(move || {
            let mut apps = winux_apps::load();
            if apps.iter().all(|app| app.id != SETTINGS) {
                apps.extend(settings_app());
            }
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
            Message::Config(config) => {
                tracing::info!("the settings have changed");
                let old = std::mem::replace(&mut self.config, config);
                self.theme = style::theme(self.config.appearance.transparency);
                if old.wallpaper != self.config.wallpaper {
                    self.control.set_wallpaper(self.config.wallpaper.clone());
                }
                // The buttons may move.
                return Task::batch([self.close_popup(), self.refresh_items()]);
            }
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
            Message::System(update) => {
                // What programs tell the user is private.
                if let Update::Notification(event) = update {
                    return self.on_notification(event);
                }
                tracing::debug!("system {update:?}");
                let quick = self.quick_height();
                let task = match update {
                    Update::Battery(battery) => {
                        self.battery = battery.map(BatteryView::new);
                        Task::none()
                    }
                    Update::Brightness(percent) => {
                        self.brightness = percent;
                        Task::none()
                    }
                    Update::Sound(sound) => self.on_sound(sound),
                    Update::Network(network) => self.on_network(network),
                    Update::Bluetooth(bluetooth) => self.on_bluetooth(bluetooth),
                    Update::Notification(_) => Task::none(),
                };
                // The panel cannot change its size while it is open.
                if self.quick_menu.is_some() && self.quick_height() != quick {
                    return Task::batch([task, self.close_quick()]);
                }
                return task;
            }
            Message::Sound(request) => self.system.sound(request),
            Message::Notification(action) => return self.on_notification_action(action),
            Message::Brightness(percent) => {
                // Do not wait for the answer, or the slider would jump back while it is moved.
                self.brightness = Some(percent);
                self.system.set_brightness(percent);
            }
            Message::QuickMenu(bar) => return self.toggle_quick(bar),
            Message::Bluetooth(request) => self.system.bluetooth(request),
            Message::BluetoothMenu(bar) => return self.open_popup(bar, Menu::Bluetooth),
            Message::Network(request) => self.system.network(request),
            Message::NetworkMenu(bar) => return self.toggle_network(bar),
            Message::NetworkPanel(message) => {
                if let (Some(menu), Some(view)) = (&mut self.network_menu, &self.network) {
                    let (request, task) = menu.form.update(view, message);
                    if let Some(request) = request {
                        self.system.network(request);
                    }
                    return task.map(Message::NetworkPanel);
                }
            }
            Message::ScrollVolume(delta) => {
                let by = self.sound.as_mut().map_or(0, |view| view.scroll(delta));
                if by != 0 {
                    self.system.sound(Request::ChangeVolume(Kind::Output, by));
                }
            }
            Message::SoundMenu(bar) => return self.open_popup(bar, Menu::Sound),
            Message::Screen(event) => return self.on_screen(event),
            Message::Surface(id, event) => return self.on_surface(id, &event),
            Message::Compositor(event) => return self.on_compositor(event),
            Message::Start(bar) => return self.toggle_start(bar),
            Message::Search(query) => {
                let selected = (!query.trim().is_empty()
                    && !self.start_sections(&query)[0].apps.is_empty())
                .then_some(0);
                if let Some(start) = &mut self.start {
                    start.question = Question::understand(&query);
                    start.query = query;
                    start.selected = selected;
                }
                return self.scroll_start(0.0);
            }
            Message::Key(id, key) if self.is_start(id) => return self.on_start_key(key),
            Message::Key(id, Named::Escape) if self.is_network(id) => return self.close_network(),
            Message::Key(id, Named::Escape) if self.is_quick(id) => return self.close_quick(),
            Message::Key(id, Named::Escape) if self.notifications.is_panel(id) => {
                return self.close_notifications();
            }
            // A click beside the search field takes the keyboard from it.
            Message::Clicked(id) if self.is_start(id) => {
                let asking = self.start.as_ref().is_some_and(Start::is_asking);
                return operation::focus(if asking { assistant::CITY } else { start::SEARCH });
            }
            Message::Ask => return self.ask(),
            Message::City(text) => {
                if let Some(question) = self.question() {
                    question.type_city(text);
                }
            }
            Message::Answer(asked, answer) => return self.on_answer(asked, answer),
            Message::Scrolled(offset) => {
                if let Some(start) = &mut self.start {
                    start.scroll = offset;
                }
            }
            Message::Item(bar, index) => return self.on_item(bar, index),
            Message::ItemMenu(bar, index) => return self.open_item_menu(bar, index, true),
            Message::BarMenu(id, x) => {
                // The panel is at the right end of its taskbar. The menu takes its place.
                let panel = self.quick_menu.as_ref().filter(|menu| menu.id == id);
                let bar = panel.map_or(id, |menu| menu.bar);
                let Some(width) = self.bars.iter().find(|it| it.id == bar).map(|it| it.width)
                else {
                    return Task::none();
                };
                let x = if panel.is_some() { width - quick::REACH + x } else { x };
                return self.open_popup(bar, Menu::Bar(x));
            }
            Message::Launch(id) => {
                if let Some(app) = self.app(&id) {
                    self.control.launch(app);
                    self.remember(&id);
                }
                return self.close_menus();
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
        } else if let Some(start) = self.start.as_ref().filter(|start| start.id == id) {
            self.view_start(start)
        } else if let Some(menu) = self.network_menu.as_ref().filter(|menu| menu.id == id) {
            let view = self.network.as_ref().map(|view| menu.view(view));
            view.unwrap_or_else(|| iced::widget::space().into())
        } else if let Some(menu) = self.quick_menu.as_ref().filter(|menu| menu.id == id) {
            self.view_quick(menu)
        } else if self.notifications.is_panel(id) {
            self.view_notifications()
        } else if let Some(banner) = self.view_banner(id) {
            banner
        } else if let Some(switcher) = self.switcher.as_ref().filter(|it| it.id == id) {
            self.view_switcher(switcher)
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
                self.bars.push(Bar {
                    screen: info.id,
                    output: info.name,
                    id,
                    width: 0.0,
                    screen_height: info.logical_size.map_or(0.0, |(_, height)| height as f32),
                });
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
            ShellEvent::OutputUpdated(info) => {
                if let Some(bar) = self.bars.iter_mut().find(|bar| bar.screen == info.id) {
                    if let Some((_, height)) = info.logical_size {
                        bar.screen_height = height as f32;
                    }
                    bar.output = info.name.or(bar.output.take());
                }
                Task::none()
            }
            ShellEvent::OutputRemoved(info) => {
                let removed = self.bars.iter().position(|bar| bar.screen == info.id);
                let Some(index) = removed else { return Task::none() };
                let bar = self.bars.remove(index).id;
                let mut tasks = vec![close(bar)];
                if self.popup.as_ref().is_some_and(|popup| popup.bar == bar) {
                    tasks.push(self.close_popup());
                }
                if self.start.as_ref().is_some_and(|start| start.bar == bar) {
                    tasks.push(self.close_start());
                }
                if self.network_menu.as_ref().is_some_and(|menu| menu.bar == bar) {
                    tasks.push(self.close_network());
                }
                if self.quick_menu.as_ref().is_some_and(|menu| menu.bar == bar) {
                    tasks.push(self.close_quick());
                }
                tasks.push(self.forget_notifications_on(bar));
                if let Some(switcher) = self.switcher.take_if(|switcher| switcher.bar == bar) {
                    tasks.push(close(switcher.id));
                }
                Task::batch(tasks)
            }
            _ => Task::none(),
        }
    }

    fn on_surface(&mut self, id: Id, event: &window::Event) -> Task<Message> {
        match event {
            // Closed again before it had appeared, when there was nothing to close yet.
            window::Event::Opened { .. } if !self.is_known(id) => return close(id),
            window::Event::Opened { .. } if self.is_start(id) => {
                return operation::focus(start::SEARCH);
            }
            window::Event::Unfocused if self.is_start(id) => return self.close_start(),
            window::Event::Closed if self.is_start(id) => self.start = None,
            window::Event::Unfocused if self.is_network(id) => return self.close_network(),
            window::Event::Closed if self.is_network(id) => self.network_menu = None,
            window::Event::Unfocused if self.is_quick(id) => return self.close_quick(),
            window::Event::Closed if self.is_quick(id) => self.quick_menu = None,
            window::Event::Unfocused if self.notifications.is_panel(id) => {
                return self.close_notifications();
            }
            window::Event::Closed
                if self.notifications.is_panel(id) || self.notifications.has_banner(id) =>
            {
                self.on_notification_closed(id);
            }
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
        Task::none()
    }

    /// Whether a surface is still wanted.
    fn is_known(&self, id: Id) -> bool {
        self.bars.iter().any(|bar| bar.id == id)
            || self.popup.as_ref().is_some_and(|popup| popup.id == id)
            || self.is_start(id)
            || self.is_network(id)
            || self.is_quick(id)
            || self.notifications.is_panel(id)
            || self.notifications.has_banner(id)
            || self.switcher.as_ref().is_some_and(|switcher| switcher.id == id)
    }

    fn on_compositor(&mut self, event: winux_ipc::Event) -> Task<Message> {
        match event {
            winux_ipc::Event::ToggleStart { output } => {
                let bar = self.bar_on(&output).map(|bar| bar.id);
                self.toggle_start(bar)
            }
            winux_ipc::Event::ToggleQuickSettings { output } => {
                let bar = self.bar_on(&output).map(|bar| bar.id);
                bar.map_or_else(Task::none, |bar| self.toggle_quick(bar))
            }
            winux_ipc::Event::Switcher { windows, selected, output } => {
                if let Some(switcher) = &mut self.switcher {
                    switcher.windows = windows;
                    switcher.selected = selected;
                    return Task::none();
                }
                let Some(bar) = self.bar_on(&output) else { return Task::none() };
                let switcher = Switcher::new(windows, selected, bar);
                let (id, settings) = (switcher.id, switcher.settings(bar));
                self.switcher = Some(switcher);
                Task::done(Message::NewLayerShell { settings, id })
            }
            winux_ipc::Event::Brightness { up } => {
                self.system.change_brightness(if up { STEP } else { -STEP });
                Task::none()
            }
            winux_ipc::Event::Volume { up } => {
                let by = if up { STEP } else { -STEP };
                self.system.sound(Request::ChangeVolume(Kind::Output, by));
                Task::none()
            }
            winux_ipc::Event::Mute { microphone } => {
                let kind = if microphone { Kind::Input } else { Kind::Output };
                self.system.sound(Request::ToggleMute(kind));
                Task::none()
            }
            winux_ipc::Event::SwitcherClosed => {
                self.switcher.take().map_or_else(Task::none, |switcher| close(switcher.id))
            }
        }
    }

    /// The taskbar on a screen, or any if the screen is not known.
    fn bar_on(&self, output: &str) -> Option<&Bar> {
        let named = self.bars.iter().find(|bar| bar.output.as_deref() == Some(output));
        named.or(self.bars.first())
    }

    fn is_start(&self, id: Id) -> bool {
        self.start.as_ref().is_some_and(|start| start.id == id)
    }

    fn toggle_start(&mut self, bar: Option<Id>) -> Task<Message> {
        if self.start.is_some() {
            return self.close_start();
        }
        let close = self.close_menus();
        let bar = self.bars.iter().find(|other| bar.is_none_or(|bar| bar == other.id));
        let Some(bar) = bar else { return close };
        let start = Start::new(bar);
        let left = self.config.taskbar.alignment == Alignment::Left;
        let (id, settings) = (start.id, start.settings(bar, left));
        self.start = Some(start);
        tracing::debug!("start opened");
        // Programs may have been installed since the last time.
        let open = Task::done(Message::NewLayerShell { settings, id });
        Task::batch([close.chain(open), self.load_apps()])
    }

    fn close_start(&mut self) -> Task<Message> {
        self.start.take().map_or_else(Task::none, |start| {
            tracing::debug!("start closed");
            close(start.id)
        })
    }

    fn on_start_key(&mut self, key: Named) -> Task<Message> {
        let Some(start) = &self.start else { return Task::none() };
        let sections = self.start_sections(&start.query);
        match key {
            Named::Escape => return self.close_start(),
            Named::Enter if start.asks_next() => return self.ask(),
            // The keys belong to the field for the city.
            _ if start.is_asking() => {}
            // The request is above the first program.
            Named::ArrowUp if start.question.is_some() && start.selected == Some(0) => {
                if let Some(start) = &mut self.start {
                    start.selected = None;
                }
            }
            Named::Enter => {
                let mut apps = sections.iter().flat_map(|section| &section.apps);
                let app = start.selected.and_then(|selected| apps.nth(selected));
                return match app.map(|app| app.id.clone()) {
                    Some(id) => self.update(Message::Launch(id)),
                    None => Task::none(),
                };
            }
            // These move the cursor in the text.
            Named::ArrowLeft | Named::ArrowRight if !start.query.is_empty() => {}
            _ => {
                let selected = start::step(&sections, start.selected, key);
                let scroll = selected.map_or(0.0, |selected| {
                    start::reveal(&sections, selected, start.scroll, start.list_height())
                });
                let moved = scroll != start.scroll;
                if let Some(start) = &mut self.start {
                    start.selected = selected;
                }
                if moved {
                    return self.scroll_start(scroll);
                }
            }
        }
        Task::none()
    }

    fn question(&mut self) -> Option<&mut Question> {
        self.start.as_mut()?.question.as_mut()
    }

    /// Does what is written in the search field.
    fn ask(&mut self) -> Task<Message> {
        let usual = self.config.weather.city.clone();
        let Some(question) = self.question() else { return Task::none() };
        match question.submit(usual.as_deref()) {
            Next::Nothing => Task::none(),
            Next::AskCity => operation::focus(assistant::CITY),
            Next::Search(task) => task,
        }
    }

    fn on_answer(
        &mut self,
        asked: Option<String>,
        answer: winux_assistant::weather::Answer,
    ) -> Task<Message> {
        // It may have been closed in the meantime.
        let Some(question) = self.question() else { return Task::none() };
        // Not the place: where the user lives is private.
        tracing::debug!("weather answer={:?}", answer.as_ref().map(|forecast| forecast.days.len()));
        let found = answer.is_ok();
        question.answer(asked.clone(), answer);
        match asked {
            Some(city) if found => {
                self.save_city(city);
                // The field with the keyboard is gone.
                operation::focus(start::SEARCH)
            }
            Some(_) => operation::focus(assistant::CITY),
            None => Task::none(),
        }
    }

    fn save_city(&mut self, city: String) {
        if let Some(path) = &self.config_path
            && let Err(err) = winux_config::save_city(path, &city)
        {
            tracing::error!("could not save {}: {err}", path.display());
        }
        // Without the file it holds until the interface ends.
        self.config.weather.city = Some(city);
    }

    fn scroll_start(&mut self, offset: f32) -> Task<Message> {
        if let Some(start) = &mut self.start {
            start.scroll = offset;
        }
        operation::scroll_to(start::LIST, AbsoluteOffset { x: 0.0, y: offset })
    }

    fn remember(&mut self, id: &str) {
        recent::add(&mut self.recent, id);
        if let Some(path) = &self.recent_path
            && let Err(err) = recent::save(path, &self.recent)
        {
            tracing::error!("could not save {}: {err}", path.display());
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
            let Menu::Item(menu) = &popup.menu else { return false };
            self.items.get(menu.index).is_none_or(|item| {
                item.id != menu.item.id || item.windows.len() != menu.item.windows.len()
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
            Click::List => return self.open_item_menu(bar, index, false),
        }
        self.close_menus()
    }

    fn on_network(&mut self, network: Option<Network>) -> Task<Message> {
        let Some(network) = network else {
            self.network = None;
            return self.close_network();
        };
        let Some(view) = &mut self.network else {
            self.network = Some(NetworkView::new(network));
            return Task::none();
        };
        let form = self.network_menu.as_mut().map(|menu| &mut menu.form);
        view.replace(network, form).map(Message::NetworkPanel)
    }

    fn is_network(&self, id: Id) -> bool {
        self.network_menu.as_ref().is_some_and(|menu| menu.id == id)
    }

    fn toggle_network(&mut self, bar: Id) -> Task<Message> {
        let was_open = self.network_menu.as_ref().is_some_and(|menu| menu.bar == bar);
        let close = self.close_menus();
        let bar = self.bars.iter().find(|other| other.id == bar);
        let (false, Some(bar)) = (was_open, bar) else { return close };
        let menu = NetworkMenu::new(bar);
        let (id, settings) = (menu.id, menu.settings(bar));
        self.network_menu = Some(menu);
        self.system.network(network::Request::Scan);
        close.chain(Task::done(Message::NewLayerShell { settings, id }))
    }

    fn close_network(&mut self) -> Task<Message> {
        self.network_menu.take().map_or_else(Task::none, |menu| close(menu.id))
    }

    fn is_quick(&self, id: Id) -> bool {
        self.quick_menu.as_ref().is_some_and(|menu| menu.id == id)
    }

    fn toggle_quick(&mut self, bar: Id) -> Task<Message> {
        let was_open = self.quick_menu.is_some();
        let close = self.close_menus();
        let bar = self.bars.iter().find(|other| other.id == bar);
        let (false, true, Some(bar)) = (was_open, self.has_quick(), bar) else { return close };
        let menu = QuickMenu { id: Id::unique(), bar: bar.id };
        let (id, settings) = (menu.id, self.quick_settings(bar));
        self.quick_menu = Some(menu);
        tracing::debug!("quick settings opened");
        close.chain(Task::done(Message::NewLayerShell { settings, id }))
    }

    fn close_quick(&mut self) -> Task<Message> {
        self.quick_menu.take().map_or_else(Task::none, |menu| close(menu.id))
    }

    pub fn close_menus(&mut self) -> Task<Message> {
        Task::batch([
            self.close_popup(),
            self.close_start(),
            self.close_network(),
            self.close_quick(),
            self.close_notifications(),
        ])
    }

    fn on_sound(&mut self, sound: Option<Sound>) -> Task<Message> {
        let height = |view: &Option<SoundView>| view.as_ref().map(status::sound_menu_height);
        let old = height(&self.sound);
        match (&mut self.sound, sound) {
            (Some(view), Some(sound)) => view.sound = sound,
            (view, sound) => *view = sound.map(SoundView::new),
        }
        // The menu cannot change its size while it is open.
        let open = self.popup.as_ref().is_some_and(|popup| matches!(popup.menu, Menu::Sound));
        if open && height(&self.sound) != old { self.close_popup() } else { Task::none() }
    }

    fn on_bluetooth(&mut self, bluetooth: Option<Bluetooth>) -> Task<Message> {
        let height = |view: &Option<BluetoothView>| view.as_ref().map(BluetoothView::menu_height);
        let old = height(&self.bluetooth);
        match (&mut self.bluetooth, bluetooth) {
            (Some(view), Some(bluetooth)) => view.bluetooth = bluetooth,
            (view, bluetooth) => *view = bluetooth.map(BluetoothView::new),
        }
        // The menu cannot change its size while it is open.
        let open = self.popup.as_ref().is_some_and(|popup| matches!(popup.menu, Menu::Bluetooth));
        if open && height(&self.bluetooth) != old { self.close_popup() } else { Task::none() }
    }

    fn open_item_menu(&mut self, bar: Id, index: usize, commands: bool) -> Task<Message> {
        let Some(item) = self.items.get(index).cloned() else { return self.close_popup() };
        self.open_popup(bar, Menu::Item(ItemMenu { index, commands, item }))
    }

    /// Opens a menu above a button, or closes it if it is the one that is open.
    fn open_popup(&mut self, bar: Id, menu: Menu) -> Task<Message> {
        let was_open = self.popup.as_ref().is_some_and(|popup| {
            let same = match (&popup.menu, &menu) {
                (Menu::Item(old), Menu::Item(new)) => {
                    (old.index, old.commands) == (new.index, new.commands)
                }
                (Menu::Sound, Menu::Sound) | (Menu::Bluetooth, Menu::Bluetooth) => true,
                _ => false,
            };
            same && popup.bar == bar
        });
        let close = self.close_menus();
        let bar = self.bars.iter().find(|other| other.id == bar);
        let (false, Some(bar)) = (was_open, bar) else { return close };
        let popup = Popup { id: Id::unique(), bar: bar.id, menu };
        let settings = self.popup_settings(&popup, bar);
        let id = popup.id;
        self.popup = Some(popup);
        close.chain(Task::done(Message::NewPopUp { settings, id }))
    }

    fn close_popup(&mut self) -> Task<Message> {
        self.popup.take().map_or_else(Task::none, |popup| close(popup.id))
    }

    fn pin(&mut self, id: String, pinned: bool) {
        let is_installed = |id: &str| self.apps.iter().any(|app| app.id == id);
        if let Some(path) = &self.config_path {
            match winux_config::save_pin(path, &id, pinned, is_installed) {
                Ok(list) => {
                    self.config.taskbar.pinned = list;
                    return;
                }
                Err(err) => tracing::error!("could not save {}: {err}", path.display()),
            }
        }
        // It cannot be saved, but holds until the interface ends.
        let list = &mut self.config.taskbar.pinned;
        list.retain(|other| *other != id);
        if pinned {
            list.push(id);
        }
    }
}

pub fn close(id: Id) -> Task<Message> {
    task::effect(Action::Window(WindowAction::Close(id)))
}

/// A right click that no button wanted. Where the pointer is does not become a message: there would be one
/// for each movement.
fn right_click(event: iced::Event, status: iced::event::Status, id: Id) -> Option<Message> {
    static LEFT: AtomicU32 = AtomicU32::new(0);
    match event {
        iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
            LEFT.store(position.x.to_bits(), Ordering::Relaxed);
            None
        }
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
            if status == iced::event::Status::Ignored =>
        {
            Some(Message::BarMenu(id, f32::from_bits(LEFT.load(Ordering::Relaxed))))
        }
        _ => None,
    }
}

/// Keys and clicks that concern the Start menu or the network panel, whether or not a part of it
/// used them.
fn menu_input(event: iced::Event, _: iced::event::Status, id: Id) -> Option<Message> {
    // Not Enter: this way is slower than that of the letters, so it could arrive after letters that were typed
    // later. The text fields send it.
    use Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Escape};
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key @ (ArrowDown | ArrowLeft | ArrowRight | ArrowUp | Escape)),
            ..
        }) => Some(Message::Key(id, key)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(_)) => Some(Message::Clicked(id)),
        _ => None,
    }
}

/// Delivers what the compositor tells us.
fn compositor() -> Task<Message> {
    let (sender, receiver) = unbounded();
    match winux_ipc::connect() {
        Ok(stream) => drop(std::thread::spawn(move || {
            for event in winux_ipc::events(stream) {
                match event {
                    Ok(event) => {
                        if sender.unbounded_send(Message::Compositor(event)).is_err() {
                            return;
                        }
                    }
                    Err(err) => tracing::warn!("message from the compositor: {err}"),
                }
            }
        })),
        Err(err) => tracing::warn!("keys such as Alt+S will not work here: {err}"),
    }
    Task::stream(receiver)
}

/// Reports the start of the next minute.
fn follow_settings(path: Option<PathBuf>, known: Config) -> Task<Message> {
    let Some(path) = path else { return Task::none() };
    let (sender, receiver) = unbounded();
    let watching = winux_config::watch(path, known, move |config| {
        let _ = sender.unbounded_send(Message::Config(config));
    });
    if let Err(err) = watching {
        tracing::warn!("changes of the settings need a restart: {err}");
    }
    Task::stream(receiver)
}

/// Our settings application as built, beside this program, if it is not installed like others.
fn settings_app() -> Option<App> {
    let program = std::env::current_exe().ok()?.with_file_name("winux-settings");
    Some(App {
        id: SETTINGS.into(),
        name: "Settings".into(),
        generic_name: Some("Winux settings".into()),
        icon: Some(SETTINGS.into()),
        command: vec![program.is_file().then_some(program)?.into_os_string().into_string().ok()?],
        visible: true,
        ..App::default()
    })
}

fn next_minute() -> Task<Message> {
    let now = Local::now();
    let elapsed = u64::from(now.second()) * 1000 + u64::from(now.timestamp_subsec_millis());
    let left = Duration::from_millis(60_010_u64.saturating_sub(elapsed));
    Task::perform(tokio::time::sleep(left), |()| Message::Tick)
}
