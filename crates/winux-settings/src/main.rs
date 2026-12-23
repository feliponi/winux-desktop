//! Settings of the desktop, in a window of their own.
//!
//! What belongs to the interface is written to its settings file, which it reads again. Sound and
//! network are changed in the services of the system.

mod about;
mod pages;
mod pictures;

use std::path::PathBuf;

use iced::{
    Alignment, Element, Length, Padding, Size, Subscription, Task,
    futures::channel::mpsc::unbounded,
    widget::{button, column, container, image, mouse_area, row, space, text},
    window,
};
use winux_apps::App;
use winux_config::{Color, Config};
use winux_system::{Receive, System, Update, network, sound};
use winux_ui::{
    entry,
    network::{Form, NetworkView},
    sound::SoundView,
    style,
};

/// Also the name of our `.desktop` file.
const APP_ID: &str = "org.winux.Settings";

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                // It would like to draw our title bar in the colors of GNOME.
                .unwrap_or_else(|_| "warn,sctk_adwaita=off,winux_settings=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let wanted = std::env::args().nth(1);
    let page = PAGES.iter().find(|(_, _, name)| Some(*name) == wanted.as_deref());
    if let (Some(wanted), None) = (&wanted, page) {
        let names: Vec<_> = PAGES.iter().map(|(.., name)| *name).collect();
        eprintln!("winux-settings: no page {wanted}\nusage: winux-settings [{}]", names.join("|"));
        std::process::exit(2);
    }
    let page = page.map_or(Page::Wallpaper, |(page, ..)| *page);
    iced::application(move || Settings::new(page), Settings::update, Settings::view)
        .title("Settings")
        .subscription(Settings::subscription)
        .theme(|settings: &Settings| style::theme(settings.config.appearance.transparency))
        .style(|_, _| iced::theme::Style {
            // The title bar may be transparent; the rest has its own background.
            background_color: iced::Color::TRANSPARENT,
            text_color: style::TEXT,
        })
        .settings(iced::Settings {
            id: Some(APP_ID.into()),
            default_text_size: 13.0.into(),
            antialiasing: true,
            ..iced::Settings::default()
        })
        .window(window::Settings {
            size: Size::new(860.0, 580.0),
            min_size: Some(Size::new(620.0, 400.0)),
            // Drawn here: Winux leaves the title bar to the programs.
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..window::Settings::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Wallpaper,
    Taskbar,
    Sound,
    Network,
    Appearance,
    Weather,
    About,
}

/// With their titles, and their names on the command line.
const PAGES: [(Page, &str, &str); 7] = [
    (Page::Wallpaper, "Wallpaper", "wallpaper"),
    (Page::Taskbar, "Taskbar", "taskbar"),
    (Page::Sound, "Sound", "sound"),
    (Page::Network, "Network", "network"),
    (Page::Appearance, "Appearance", "appearance"),
    (Page::Weather, "Weather", "weather"),
    (Page::About, "About", "about"),
];

pub struct Settings {
    page: Page,
    config: Config,
    path: Option<PathBuf>,
    /// Why the last change could not be saved.
    problem: Option<String>,
    /// Absent if the services cannot be reached.
    system: Option<System>,
    sound: Option<SoundView>,
    network: Option<NetworkView>,
    form: Form,
    apps: Vec<App>,
    pictures: Vec<(PathBuf, image::Handle)>,
    /// The path that is being typed.
    typed: String,
    /// The same for the city of the weather, if it was changed.
    city: Option<String>,
    facts: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Page(Page),
    System(Update),
    Apps(Vec<App>),
    Picture(PathBuf, image::Handle),
    /// The settings file was changed, here or elsewhere.
    Config(Config),
    /// A picture was chosen.
    Image(PathBuf),
    /// It can be used, or why not.
    Checked(Result<PathBuf, String>),
    Color(Color),
    Typed(String),
    SubmitPath,
    City(String),
    SubmitCity,
    Transparency(bool),
    Align(winux_config::Alignment),
    Unpin(String),
    Sound(sound::Request),
    Network(winux_ui::network::Message),
    Window(Button),
}

/// Parts of the frame of the window.
#[derive(Debug, Clone, Copy)]
pub enum Button {
    Drag,
    Resize,
    Minimize,
    Maximize,
    Close,
}

impl Settings {
    fn new(page: Page) -> (Self, Task<Message>) {
        let path = winux_config::default_path();
        let loaded = path.as_deref().map(Config::load).unwrap_or_else(|| Ok(Config::default()));
        let problem = loaded.as_ref().err().map(|err| err.to_string());
        let config = loaded.unwrap_or_default();

        let (updates, received) = unbounded();
        let system_updates = updates.clone();
        let system = winux_system::start(Receive::Nothing, move |update| {
            let _ = system_updates.unbounded_send(Message::System(update));
        });
        let system = system.inspect_err(|err| tracing::error!("no system services: {err}")).ok();
        if let Some(path) = path.clone() {
            let updates = updates.clone();
            let watching = winux_config::watch(path, config.clone(), move |config| {
                let _ = updates.unbounded_send(Message::Config(config));
            });
            if let Err(err) = watching {
                tracing::warn!("cannot follow the settings file: {err}");
            }
        }
        std::thread::spawn(move || {
            let _ = updates.unbounded_send(Message::Apps(winux_apps::load()));
            for path in pictures::find() {
                if let Some(preview) = pictures::preview(&path)
                    && updates.unbounded_send(Message::Picture(path, preview)).is_err()
                {
                    return;
                }
            }
        });
        let settings = Self {
            page,
            config,
            path,
            problem,
            system,
            sound: None,
            network: None,
            form: Form::default(),
            apps: Vec::new(),
            pictures: Vec::new(),
            typed: String::new(),
            city: None,
            facts: about::facts(),
        };
        settings.scan();
        (settings, Task::stream(received))
    }

    /// Looks for networks if they are shown.
    fn scan(&self) {
        if self.page == Page::Network
            && let Some(system) = &self.system
        {
            system.network(network::Request::Scan);
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::none()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Page(page) => {
                self.page = page;
                self.form = Form::default();
                self.scan();
            }
            Message::System(Update::Sound(sound)) => match (&mut self.sound, sound) {
                (Some(view), Some(sound)) => view.sound = sound,
                (view, sound) => *view = sound.map(SoundView::new),
            },
            Message::System(Update::Network(network)) => match (&mut self.network, network) {
                (Some(view), Some(network)) => {
                    let form = (self.page == Page::Network).then_some(&mut self.form);
                    return view.replace(network, form).map(Message::Network);
                }
                (view, network) => {
                    *view = network.map(NetworkView::new);
                    // Requests from before the service was there are dropped.
                    self.scan();
                }
            },
            Message::System(_) => {}
            Message::Apps(apps) => self.apps = apps,
            Message::Picture(path, preview) => self.pictures.push((path, preview)),
            Message::Config(config) => {
                self.config = config;
                self.problem = None;
            }
            Message::Image(image) => {
                // The file may be on a network that does not answer.
                let (sender, receiver) = unbounded();
                std::thread::spawn(move || {
                    let checked = pictures::check(&image).map(|()| image);
                    let _ = sender.unbounded_send(Message::Checked(checked));
                });
                return Task::stream(receiver);
            }
            Message::Checked(Ok(image)) => {
                let color = self.config.wallpaper.color;
                let wallpaper = winux_config::Wallpaper { image: Some(image), color };
                self.save(|path| winux_config::save_wallpaper(path, &wallpaper));
            }
            Message::Checked(Err(problem)) => self.problem = Some(problem),
            Message::Color(color) => {
                let wallpaper = winux_config::Wallpaper { image: None, color };
                self.save(|path| winux_config::save_wallpaper(path, &wallpaper));
            }
            Message::Typed(typed) => self.typed = typed,
            Message::SubmitPath => {
                let typed = self.typed.trim();
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let path = match typed.strip_prefix("~/") {
                    Some(rest) => home.join(rest),
                    // Our own working directory means nothing to the interface.
                    None => home.join(typed),
                };
                if !typed.is_empty() {
                    return self.update(Message::Image(path));
                }
            }
            Message::City(city) => self.city = Some(city),
            Message::SubmitCity => {
                if let Some(city) = self.city.take() {
                    self.save(|path| winux_config::save_city(path, &city));
                }
            }
            Message::Transparency(on) => {
                self.save(|path| winux_config::save_transparency(path, on));
            }
            Message::Align(alignment) => {
                self.save(|path| winux_config::save_alignment(path, alignment));
            }
            Message::Unpin(id) => {
                let apps = std::mem::take(&mut self.apps);
                let is_installed = |id: &str| apps.iter().any(|app| app.id == id);
                self.save(|path| {
                    winux_config::save_pin(path, &id, false, is_installed).map(|_| ())
                });
                self.apps = apps;
            }
            Message::Sound(request) => {
                if let Some(system) = &self.system {
                    system.sound(request);
                }
            }
            Message::Network(message) => {
                let Some(view) = &self.network else { return Task::none() };
                let (request, task) = self.form.update(view, message);
                if let (Some(request), Some(system)) = (request, &self.system) {
                    system.network(request);
                }
                return task.map(Message::Network);
            }
            Message::Window(button) => {
                return window::oldest().and_then(move |id| match button {
                    Button::Drag => window::drag(id),
                    Button::Resize => window::drag_resize(id, window::Direction::SouthEast),
                    Button::Minimize => window::minimize(id, true),
                    Button::Maximize => window::toggle_maximize(id),
                    Button::Close => window::close(id),
                });
            }
        }
        Task::none()
    }

    /// Changes the file and shows what is in it now.
    fn save(&mut self, change: impl FnOnce(&std::path::Path) -> winux_config::Result<()>) {
        let Some(path) = &self.path else {
            self.problem = Some("there is no home directory to save this in".into());
            return;
        };
        match change(path).and_then(|()| Config::load(path)) {
            Ok(config) => {
                self.config = config;
                self.problem = None;
            }
            Err(err) => self.problem = Some(err.to_string()),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let list = PAGES.iter().map(|(page, title, _)| {
            entry((*title).to_string(), Message::Page(*page), *page == self.page)
        });
        let title = PAGES.iter().find(|(page, ..)| *page == self.page).map_or("", |it| it.1);
        let problem = self.problem.as_ref().map(|problem| {
            container(text(format!("Not saved: {problem}")))
                .padding(10)
                .width(Length::Fill)
                .style(style::warning)
        });
        let content = column![text(title).size(22)]
            .push(problem)
            .push(self.view_page())
            .spacing(14)
            .width(Length::Fill);
        let body = row![
            column(list).spacing(2).width(170),
            container(content).padding(Padding::ZERO.left(18.0)).height(Length::Fill)
        ]
        .height(Length::Fill)
        .padding(Padding::from([4, 14]));
        // There is no frame to pull at.
        let corner = mouse_area(space().width(14).height(14))
            .interaction(iced::mouse::Interaction::ResizingDiagonallyDown)
            .on_press(Message::Window(Button::Resize));
        let page = column![body, container(corner).align_right(Length::Fill)];
        column![container(title_bar()).style(style::title_bar), container(page).style(style::page)]
            .into()
    }
}

fn title_bar<'a>() -> Element<'a, Message> {
    let part = |label: &'static str, part| {
        button(container(text(label).size(14)).center(Length::Fill))
            .padding(0)
            .width(44)
            .height(Length::Fill)
            .style(style::flat(false))
            .on_press(Message::Window(part))
    };
    let title = container(text("Settings")).center_y(Length::Fill).width(Length::Fill);
    let title = mouse_area(title.padding(Padding::ZERO.left(14.0)))
        .on_press(Message::Window(Button::Drag))
        .on_double_click(Message::Window(Button::Maximize));
    row![title, part("–", Button::Minimize), part("□", Button::Maximize), part("×", Button::Close)]
        .align_y(Alignment::Center)
        .height(34)
        .into()
}
