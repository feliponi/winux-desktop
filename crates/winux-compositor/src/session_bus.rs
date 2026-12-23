//! A D-Bus session bus for the programs in this session.
//!
//! In a window, the bus of the user belongs to the host desktop. There it receives the
//! notifications, and programs that run only once would open their windows there.

use std::{
    io::{self, BufRead, BufReader},
    process::{Child, Command, Stdio},
};

pub struct SessionBus {
    daemon: Child,
    address: String,
}

impl SessionBus {
    /// `environment` prepares a command to run in this session: the bus starts programs, too.
    pub fn start(environment: impl FnOnce(&mut Command)) -> io::Result<Self> {
        // It must not stay behind if the compositor crashes.
        let mut command = Command::new("setpriv");
        command
            .args(["--pdeathsig", "TERM", "dbus-daemon"])
            .args(["--session", "--nofork", "--nopidfile", "--print-address"])
            .env("XDG_CURRENT_DESKTOP", "Winux")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            // It tells about every program it starts.
            .stderr(Stdio::null());
        environment(&mut command);
        let mut daemon = command.spawn()?;
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().expect("just requested")).read_line(&mut address)?;
        let bus = Self { daemon, address: address.trim().into() };
        // Dropping it ends the program.
        if bus.address.is_empty() { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(bus) }
    }

    pub fn address(&self) -> &str {
        &self.address
    }
}

impl Drop for SessionBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
