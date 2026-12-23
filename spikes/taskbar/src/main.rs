//! Taskbar with a Start popup, to measure memory, idle CPU and popup latency.

use std::{path::PathBuf, time::Duration};

use iced::{
    Alignment, Background, Border, Color, Element, Length, Size, Subscription, Task,
    widget::{button, column, container, image, row, space, text, text_input},
    window,
};
use iced_exwlshell::{
    actions::IcedNewPopupSettings,
    daemon,
    reexport::{Anchor, LayerSize, PixelSize, PopupAnchor, PopupGravity},
    settings::{LayerShellSettings, Settings},
    to_exwlshell_message,
};
use iced_runtime::{Action, task, window::Action as WindowAction};

const HEIGHT: u32 = 48;
const FRAMES: usize = 180;
const MENU: (u32, u32) = (640, 720);

fn main() -> Result<(), iced_exwlshell::Error> {
    daemon(Taskbar::new, || "winux-taskbar".to_string(), Taskbar::update, Taskbar::view)
        .subscription(Taskbar::subscription)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                size: LayerSize::fill_width(HEIGHT),
                exclusive_zone: HEIGHT as i32,
                anchor: Anchor::Bottom | Anchor::Left | Anchor::Right,
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

struct Taskbar {
    icons: Vec<image::Handle>,
    width: f32,
    menu: Option<window::Id>,
    search: String,
    time: String,
    /// Frame times while the menu slides, to measure animation. Set ANIMATE=1.
    frames: Vec<std::time::Instant>,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
enum Message {
    Start,
    Search(String),
    Tick,
    Frame(std::time::Instant),
    Window(window::Id, window::Event),
}

fn now() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

/// Real application icons, so that decoding and caching them is part of the measurement.
fn icons() -> Vec<image::Handle> {
    let mut paths: Vec<PathBuf> = ["48x48", "64x64", "128x128", "256x256"]
        .iter()
        .filter_map(|size| std::fs::read_dir(format!("/usr/share/icons/hicolor/{size}/apps")).ok())
        .flat_map(|dir| dir.flatten().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .collect();
    paths.sort();
    paths.into_iter().take(18).map(image::Handle::from_path).collect()
}

impl Taskbar {
    fn new() -> (Self, Task<Message>) {
        let icons = icons();
        println!("taskbar: {} icons", icons.len());
        (Self { icons, width: 0.0, menu: None, search: String::new(), time: now(), frames: Vec::new() }, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(Duration::from_secs(60)).map(|_| Message::Tick),
            window::events().map(|(id, event)| Message::Window(id, event)),
            if self.menu.is_some() && self.frames.len() <= FRAMES && std::env::var_os("ANIMATE").is_some() {
                window::frames().map(Message::Frame)
            } else {
                Subscription::none()
            },
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Start => {
                if let Some(id) = self.menu.take() {
                    return task::effect(Action::Window(WindowAction::Close(id)));
                }
                let id = window::Id::unique();
                self.menu = Some(id);
                self.search.clear();
                let bar = PixelSize::px(self.width.max(1.0) as u32, HEIGHT);
                let settings = IcedNewPopupSettings::on_current_surface(
                    PixelSize::px(MENU.0, MENU.1),
                    (0, 0),
                    bar,
                )
                .anchor(PopupAnchor::Top)
                .gravity(PopupGravity::Top);
                return Task::done(Message::NewPopUp { settings, id });
            }
            Message::Search(text) => {
                println!("taskbar: search {text}");
                self.search = text;
            }
            Message::Frame(at) => {
                self.frames.push(at);
                if self.frames.len() == FRAMES {
                    let mut gaps: Vec<_> = self.frames.windows(2).map(|pair| (pair[1] - pair[0]).as_micros()).collect();
                    gaps.sort();
                    let mean = gaps.iter().sum::<u128>() / gaps.len() as u128;
                    println!("taskbar: frame mean {mean} us, median {}, p95 {}", gaps[gaps.len() / 2], gaps[gaps.len() * 95 / 100]);
                }
            }
            Message::Tick => self.time = now(),
            Message::Window(id, event) => match event {
                window::Event::Opened { .. } if self.menu == Some(id) => {
                    return iced::widget::operation::focus("search");
                }
                window::Event::Opened { size, .. } | window::Event::Resized(size)
                    if self.menu != Some(id) =>
                {
                    let Size { width, .. } = size;
                    self.width = width;
                }
                window::Event::Closed if self.menu == Some(id) => {
                    println!("taskbar: menu closed");
                    self.menu = None;
                }
                _ => {}
            },
            _ => {}
        }
        Task::none()
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if self.menu == Some(id) { self.menu() } else { self.bar() }
    }

    fn bar(&self) -> Element<'_, Message> {
        let start = button(text("Start").size(14)).on_press(Message::Start).height(36);
        let icons = self.icons.iter().take(5).map(|icon| image(icon.clone()).width(28).into());
        let center = row![start].extend(icons).spacing(10).align_y(Alignment::Center);
        let clock = container(text(&self.time).size(13)).align_right(Length::Fill).padding(12);
        container(
            row![space::horizontal().width(Length::Fill), center, clock]
                .align_y(Alignment::Center)
                .height(Length::Fill),
        )
        .style(|_| panel(0.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn menu(&self) -> Element<'_, Message> {
        let search = text_input("Search for apps", &self.search)
            .on_input(Message::Search)
            .id("search")
            .padding(10);
        let grid = self.icons.chunks(6).map(|line| {
            row(line.iter().enumerate().map(|(index, icon)| {
                column![image(icon.clone()).width(40), text(format!("App {index}")).size(12)]
                    .align_x(Alignment::Center)
                    .spacing(6)
                    .width(Length::Fill)
                    .into()
            }))
            .into()
        });
        container(
            column![search, text("Pinned").size(15), column(grid).spacing(28)]
                .spacing(24)
                .padding(iced::Padding::new(32.0).top(32.0 + (self.frames.len() % 60) as f32)),
        )
        .style(|_| panel(8.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

fn panel(radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb8(0xf3, 0xf3, 0xf3))),
        text_color: Some(Color::from_rgb8(0x1b, 0x1b, 0x1b)),
        border: Border {
            radius: radius.into(),
            width: 1.0,
            color: Color::from_rgb8(0xd0, 0xd0, 0xd0),
        },
        ..Default::default()
    }
}
