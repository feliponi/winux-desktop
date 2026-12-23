use std::{
    ffi::OsString,
    io,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};

use crate::{App, entry::DESKTOP_NAME};

/// Terminals to use for text programs, with the option that introduces a command.
const TERMINALS: [(&str, &str); 6] = [
    ("xdg-terminal-exec", ""),
    ("foot", ""),
    ("alacritty", "-e"),
    ("gnome-terminal", "--"),
    ("konsole", "-e"),
    ("xterm", "-e"),
];

/// Starts an application that keeps running if the caller stops. With an activation token its
/// window may come to the front.
pub fn launch(app: &App, token: Option<&str>) -> io::Result<()> {
    if !app.terminal {
        return spawn(app, &app.command, token);
    }
    for (terminal, option) in TERMINALS {
        let words = [terminal, option].into_iter().filter(|word| !word.is_empty());
        let command: Vec<String> =
            words.map(Into::into).chain(app.command.iter().cloned()).collect();
        match spawn(app, &command, token) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            result => return result,
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "no terminal is installed"))
}

fn spawn(app: &App, command: &[String], token: Option<&str>) -> io::Result<()> {
    let host_bus = std::env::var_os(winux_ipc::HOST_BUS);
    let mut child =
        prepare(app, command, token, host_bus).ok_or(io::ErrorKind::InvalidInput)?.spawn()?;
    // Collect the exit status so that finished programs do not remain as zombies.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn prepare(
    app: &App,
    command: &[String],
    token: Option<&str>,
    host_bus: Option<OsString>,
) -> Option<Command> {
    let [program, args @ ..] = command else { return None };
    let mut process = Command::new(program);
    process.args(args).stdin(Stdio::null()).env("XDG_CURRENT_DESKTOP", DESKTOP_NAME);
    for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
        match token {
            Some(token) => process.env(name, token),
            None => process.env_remove(name),
        };
    }
    // A group of its own: signals for the shell, such as Ctrl+C, do not reach it.
    process.process_group(0);
    if let Some(dir) = &app.working_dir {
        process.current_dir(dir);
    }
    // Snaps only start if they can reach systemd, which is on the bus of the user.
    if let Some(bus) = host_bus.filter(|_| app.snap) {
        process.env("DBUS_SESSION_BUS_ADDRESS", bus);
    }
    Some(process)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_snaps_get_the_bus_of_the_host() {
        let bus = |snap, host: Option<&str>| {
            let app = App { snap, ..App::default() };
            let process = prepare(&app, &["test".into()], None, host.map(Into::into)).unwrap();
            let mut variables = process.get_envs();
            variables
                .find(|(name, _)| *name == "DBUS_SESSION_BUS_ADDRESS")
                .and_then(|(_, value)| Some(value?.to_string_lossy().into_owned()))
        };
        assert_eq!(bus(true, Some("unix:path=/host")).as_deref(), Some("unix:path=/host"));
        assert_eq!(bus(false, Some("unix:path=/host")), None);
        assert_eq!(bus(true, None), None);
    }
}
