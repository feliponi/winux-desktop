//! The desktop interface: wallpaper, taskbar, Start menu and window switcher.

mod app;
mod assistant;
mod bluetooth;
mod icons;
mod layout;
mod network;
mod notifications;
mod quick;
mod recent;
mod start;
mod status;
mod switcher;
mod taskbar;
mod tasks;
mod wallpaper;
mod wayland;

use std::cell::RefCell;

use iced_exwlshell::{
    daemon,
    settings::{LayerShellSettings, Settings, StartMode},
    shell,
};
use wayland_client::Connection;

use crate::app::Shell;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,winux_shell=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let path = winux_config::default_path();
    let config = path.as_deref().map(winux_config::Config::load_or_default).unwrap_or_default();
    let connection = Connection::connect_to_env()?;
    let (control, windows) = wayland::start_thread(connection.clone(), config.wallpaper.clone())?;
    let (updates, system_updates) = iced::futures::channel::mpsc::unbounded();
    let system = winux_system::start(winux_system::Receive::Notifications, move |update| {
        let _ = updates.unbounded_send(update);
    })?;
    let (shell_broadcast, screens) = shell::channel();

    // The toolkit may call this more than once in theory, but the window list has one reader.
    let start =
        RefCell::new(Some((config, path, control, windows, screens, (system, system_updates))));
    let new = move || {
        let (config, path, control, windows, screens, system) =
            start.borrow_mut().take().expect("the interface starts once");
        Shell::new(config, path, control, windows, screens, system)
    };
    daemon(new, || "winux-shell".to_string(), Shell::update, Shell::view)
        .subscription(Shell::subscription)
        .theme(|shell: &Shell, _| shell.theme.clone())
        .style(|_, _| iced::theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: winux_ui::style::TEXT,
        })
        .settings(Settings {
            // Every screen gets its own taskbar once it is known.
            layer_settings: LayerShellSettings {
                start_mode: StartMode::Background,
                ..LayerShellSettings::default()
            },
            default_text_size: 13.0.into(),
            antialiasing: true,
            with_connection: Some(connection.into()),
            shell_broadcast,
            ..Settings::default()
        })
        .run()?;
    Ok(())
}
