use std::{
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
    let [program, args @ ..] = command else { return Err(io::ErrorKind::InvalidInput.into()) };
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
    let mut child = process.spawn()?;
    // Collect the exit status so that finished programs do not remain as zombies.
    std::thread::spawn(move || child.wait());
    Ok(())
}
