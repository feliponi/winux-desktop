//! Winux compositor. Inside another desktop it opens a window, from a text console it takes the screen.

mod backend;
mod cli;
mod cursor;
mod dmabuf;
mod focus;
mod grabs;
mod handlers;
mod hardware;
mod input;
#[cfg(feature = "test-input")]
mod input_script;
mod keybindings;
mod keyboard;
mod label;
mod pointer_theme;
mod render;
mod screens;
mod session_bus;
mod state;
mod switcher;
mod taskbar;
mod title_bar;
mod windows;
mod winit;
mod xwayland;

use smithay::reexports::{
    calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
    wayland_server::Display,
};

use crate::state::Winux;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                // One warning is enough if there is no X11, instead of two for each number tried.
                .unwrap_or_else(|_| {
                    "warn,smithay::xwayland::x11_sockets=error,winux_compositor=info".into()
                }),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = match cli::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("winux-compositor: {message}");
            eprintln!(
                "usage: winux-compositor [--command <program>] [--exit-after <seconds>] \
                 [--scale <0.5-4>] [--outputs <1-4>] [--no-xwayland]"
            );
            std::process::exit(2);
        }
    };

    let mut event_loop: EventLoop<'static, Winux> = EventLoop::try_new()?;
    let display: Display<Winux> = Display::new()?;
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let init =
        if is_set("WAYLAND_DISPLAY") || is_set("DISPLAY") { winit::init } else { hardware::init };
    let mut state = init(&event_loop, display, &args)?;

    if let Some(after) = args.exit_after {
        event_loop.handle().insert_source(
            Timer::from_duration(after),
            |_, _, state: &mut Winux| {
                state.loop_signal.stop();
                TimeoutAction::Drop
            },
        )?;
    }
    #[cfg(feature = "test-input")]
    if let Some(path) = &args.input_script {
        state.script = Some(input_script::parse(&std::fs::read_to_string(path)?)?);
        state.scripted = true;
    }
    let settings = winux_config::default_path();
    #[cfg(feature = "test-input")]
    let settings = args.config.clone().or(settings);
    if let Some(path) = settings {
        state.follow_settings(path);
    }
    // The command may be an X11 application, so it waits until Xwayland is ready or has failed.
    state.startup_command = args.command;
    if args.xwayland {
        state.start_xwayland();
    } else {
        state.run_startup_command();
    }

    event_loop.run(None, &mut state, |state| {
        state.space.refresh();
        state.popups.cleanup();
        state.check_cursor();
        if state.redraw_queued && state.backend.ready() {
            state.redraw();
        }
        if let Err(err) = state.display_handle.flush_clients() {
            tracing::warn!(%err, "could not flush clients");
        }
    })?;
    tracing::info!("frames={}", state.frames);
    Ok(())
}
