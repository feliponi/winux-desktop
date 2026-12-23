//! Messages from the compositor to the interface: one JSON object per line on a Unix socket.

use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Environment variable with the path of the socket, for programs started by the compositor.
pub const SOCKET: &str = "WINUX_SOCKET";

/// Environment variable with the session bus of the host, if programs here have one of their own.
pub const HOST_BUS: &str = "WINUX_HOST_BUS";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    /// The key for the Start menu was pressed. `output` is the name of the screen to use.
    ToggleStart {
        output: String,
    },
    /// The key for the quick settings was pressed.
    ToggleQuickSettings {
        output: String,
    },
    /// The user is choosing a window. Sent again after every change.
    Switcher {
        windows: Vec<SwitcherWindow>,
        selected: usize,
        output: String,
    },
    /// The choice was made or given up.
    SwitcherClosed,
    /// A key for the brightness of the screen was pressed.
    Brightness {
        up: bool,
    },
    Volume {
        up: bool,
    },
    Mute {
        microphone: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitcherWindow {
    pub app_id: String,
    pub title: String,
}

/// There is one interface; the rest is room for tests and tools.
const MAX_CLIENTS: usize = 8;

/// The compositor's end. Nothing here waits for the other side.
pub struct Server {
    path: PathBuf,
    listener: UnixListener,
    clients: Vec<UnixStream>,
}

impl Server {
    /// Listens at `path`, which must belong to this session alone: a file left there is replaced.
    pub fn bind(path: PathBuf) -> io::Result<Self> {
        match fs::remove_file(&path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        Ok(Self { path, listener, clients: Vec::new() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// For waiting until `accept` has something to do.
    pub fn listener(&self) -> &UnixListener {
        &self.listener
    }

    /// Takes in everyone who is waiting to connect, up to a limit.
    pub fn accept(&mut self) -> io::Result<()> {
        loop {
            let client = match self.listener.accept() {
                Ok((client, _)) => client,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::ConnectionAborted => continue,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            };
            self.clients.retain_mut(is_connected);
            if self.clients.len() < MAX_CLIENTS && client.set_nonblocking(true).is_ok() {
                self.clients.push(client);
            }
        }
    }

    /// Tells everyone. Those who left, or stopped reading long ago, are forgotten.
    pub fn send(&mut self, event: &Event) {
        let mut line = serde_json::to_vec(event).expect("events are plain data");
        line.push(b'\n');
        self.clients.retain_mut(|client| client.write_all(&line).is_ok());
    }
}

/// Clients have nothing to say, so all there is to read is the end of the connection.
fn is_connected(client: &mut UnixStream) -> bool {
    match client.read(&mut [0; 64]) {
        Ok(length) => length > 0,
        Err(err) => err.kind() == io::ErrorKind::WouldBlock,
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Connects to the compositor that started this program.
pub fn connect() -> io::Result<UnixStream> {
    let path = env::var_os(SOCKET)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{SOCKET} is not set")))?;
    UnixStream::connect(path)
}

/// Reads events until the compositor ends. Lines that are not understood are errors, after which
/// reading may go on.
pub fn events(stream: UnixStream) -> impl Iterator<Item = io::Result<Event>> {
    BufReader::new(stream).lines().map(|line| Ok(serde_json::from_str(&line?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Event {
        Event::ToggleStart { output: "a".into() }
    }

    fn server(name: &str) -> Server {
        let file = format!("winux-ipc-{name}-{}.sock", std::process::id());
        Server::bind(env::temp_dir().join(file)).unwrap()
    }

    #[test]
    fn connections_do_not_pile_up() {
        let mut server = server("many");
        for _ in 0..3 * MAX_CLIENTS {
            drop(UnixStream::connect(server.path()).unwrap());
            server.accept().unwrap();
        }
        assert_eq!(server.clients.len(), 1);
        let connect = |_| UnixStream::connect(server.path()).unwrap();
        let _open: Vec<_> = (0..2 * MAX_CLIENTS).map(connect).collect();
        server.accept().unwrap();
        assert_eq!(server.clients.len(), MAX_CLIENTS);
    }

    #[test]
    fn everyone_connected_gets_events() {
        let mut server = server("events");
        let clients = [(); 2].map(|()| UnixStream::connect(server.path()).unwrap());
        server.accept().unwrap();
        server.send(&start());
        for client in clients {
            assert_eq!(events(client).next().unwrap().unwrap(), start());
        }
    }

    #[test]
    fn titles_with_line_breaks_stay_on_one_line() {
        let window = SwitcherWindow { app_id: "a".into(), title: "one\ntwo \"three\"".into() };
        let event = Event::Switcher { windows: vec![window], selected: 0, output: "a".into() };
        let mut server = server("titles");
        let client = UnixStream::connect(server.path()).unwrap();
        server.accept().unwrap();
        server.send(&event);
        assert_eq!(events(client).next().unwrap().unwrap(), event);
    }

    #[test]
    fn those_who_leave_or_do_not_read_are_forgotten() {
        let mut server = server("gone");
        let leaves = UnixStream::connect(server.path()).unwrap();
        let _silent = UnixStream::connect(server.path()).unwrap();
        server.accept().unwrap();
        assert_eq!(server.clients.len(), 2);
        drop(leaves);
        server.send(&start());
        assert_eq!(server.clients.len(), 1);
        for _ in 0..100_000 {
            server.send(&start());
        }
        assert!(server.clients.is_empty());
    }

    #[test]
    fn unknown_events_do_not_end_the_connection() {
        let (mut writer, reader) = UnixStream::pair().unwrap();
        writer
            .write_all(b"{\"event\":\"new\"}\n{\"event\":\"toggle-start\",\"output\":\"a\"}\n")
            .unwrap();
        drop(writer);
        let mut events = events(reader);
        assert!(events.next().unwrap().is_err());
        assert_eq!(events.next().unwrap().unwrap(), start());
        assert!(events.next().is_none());
    }

    #[test]
    fn the_socket_file_is_replaced_and_removed() {
        let first = server("file");
        let path = first.path().to_path_buf();
        std::mem::forget(first);
        let second = Server::bind(path.clone()).unwrap();
        assert!(path.exists());
        drop(second);
        assert!(!path.exists());
    }
}
