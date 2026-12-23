//! A message bus for one test alone, so that nothing on this computer is touched.

use std::{
    fmt::Debug,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    time::Duration,
};

use tokio::{
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::timeout,
};
use zbus::{Connection, connection::Builder, object_server::Interface};

/// A program that ends with the test.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Bus {
    pub daemon: Running,
    address: String,
}

impl Bus {
    pub fn new() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("the tests need dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        Self { daemon: Running(daemon), address: address.trim().into() }
    }

    pub async fn connect(&self) -> Connection {
        Builder::address(self.address.as_str()).build().await.unwrap()
    }

    /// Starts a fake service. It ends when the connection is closed.
    pub async fn serve(&self, name: &str, path: &str, object: impl Interface) -> Connection {
        let builder = Builder::address(self.address.as_str());
        builder.serve_at(path, object).name(name).build().await.unwrap()
    }

    /// Starts one of the fake services of python3-dbusmock.
    pub fn mock(&self, arguments: &[&str]) -> Running {
        // Not the one of a virtual environment that may be active: it lacks the module.
        let child = Command::new("/usr/bin/python3")
            .args(["-m", "dbusmock", "--system"])
            .args(arguments)
            .env("DBUS_SYSTEM_BUS_ADDRESS", &self.address)
            .stdout(Stdio::null())
            .spawn();
        Running(child.expect("the tests need python3"))
    }
}

pub struct States<T>(pub UnboundedReceiver<Option<T>>);

impl<T: PartialEq + Debug> States<T> {
    /// Waits for a state, skipping others: the same one may be reported more than once.
    pub async fn expect(&mut self, wanted: Option<T>) {
        let wait = async { while self.0.recv().await.expect("still following") != wanted {} };
        timeout(Duration::from_secs(10), wait).await.unwrap_or_else(|_| panic!("no {wanted:?}"));
    }

    /// Waits for a state that fits, and returns it.
    pub async fn wait(&mut self, fits: impl Fn(&T) -> bool) -> T {
        let mut last = None;
        let wait = async {
            loop {
                match self.0.recv().await.expect("still following") {
                    Some(state) if fits(&state) => return state,
                    other => last = other,
                }
            }
        };
        let result = timeout(Duration::from_secs(10), wait).await;
        result.unwrap_or_else(|_| panic!("the wanted state did not come, the last was {last:?}"))
    }
}

/// Follows a service beside the steps of a test.
pub async fn beside<T>(
    follow: impl AsyncFn(&dyn Fn(Option<T>)) -> zbus::Result<()>,
    steps: impl AsyncFnOnce(States<T>),
) {
    let (send, states) = unbounded_channel();
    let report = move |state| {
        let _ = send.send(state);
    };
    tokio::select! {
        result = follow(&report) => panic!("ended early: {result:?}"),
        () = steps(States(states)) => {}
    }
}
